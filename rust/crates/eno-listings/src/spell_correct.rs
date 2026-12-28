//! `src/lib/spell-correct.ts`; unit `shared:lib#54`, note `shared-lib-54.md`. A typo in a search that found nothing: "iphnoe" is "iphone".
//!
//! ⛔ Only the route decides that a search found nothing; this only proposes. A candidate is a word of 4 or more plain letters that is not
//! a known word; its first letter must stand, and it may be 1 edit off up to 5 letters, 2 from 6.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use eno_base::{
    fold::fold,
    search_synonyms::{condition_word_mask, synonym_groups},
    taxonomy::TAXONOMY,
};
use eno_db::{Db, sqlx};
use js_compat::text::{is_space, nfc, to_lower_case, trim};
use regress::Regex;
use serde::Deserialize;
use tokio::{sync::OnceCell, time::Instant};

use crate::{live_brands::LiveBrands, model_pages::MODEL_LINEAGE};

/// Folded word to priority: 3 product lines and their brands, 2 taxonomy and synonyms, 1 names of live brands.
type Vocab = HashMap<String, u8>;

const VOCAB_TTL: Duration = Duration::from_millis(10 * 60_000);

struct Held {
    /// When the read began.
    at: Instant,
    /// Shared by all who ask while it is under way.
    vocab: Arc<OnceCell<Arc<Vocab>>>,
}

/// The vocabulary with the live brands, kept for 10 minutes. One for the process.
#[derive(Clone, Default)]
pub struct VocabCache {
    held: Arc<Mutex<Option<Held>>>,
}

impl std::fmt::Debug for VocabCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VocabCache")
    }
}

impl VocabCache {
    fn held(&self) -> MutexGuard<'_, Option<Held>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The static words plus `brands()`, the normalized names of the live brands. A failed read gives the static words and is not
    /// kept.
    async fn vocab<F, Fut>(&self, brands: F) -> Arc<Vocab>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Vec<String>, String>>,
    {
        let cell = {
            let mut held = self.held();
            match &*held {
                Some(kept) if kept.at.elapsed() < VOCAB_TTL => Arc::clone(&kept.vocab),
                _ => {
                    let vocab = Arc::default();
                    *held = Some(Held {
                        at: Instant::now(),
                        vocab: Arc::clone(&vocab),
                    });
                    vocab
                }
            }
        };
        let read = cell.get_or_init(move || async move {
            let mut vocab = static_vocab();
            match brands().await {
                Ok(names) => {
                    for word in names.iter().flat_map(|name| words_of(name)) {
                        vocab.entry(word).or_insert(1);
                    }
                }
                Err(error) => {
                    tracing::error!(%error, "[spell-correct] brand vocabulary read failed — static words only");
                    *self.held() = None;
                }
            }
            Arc::new(vocab)
        });
        Arc::clone(read.await)
    }
}

/// Folded single words of 3 or more characters out of a phrase.
fn words_of(s: &str) -> Vec<String> {
    fold(s)
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|w| w.len() >= 3)
        .map(str::to_owned)
        .collect()
}

/// The words that ship with the program: product lines and brands, the taxonomy, the synonyms.
fn static_vocab() -> Vocab {
    let mut vocab = Vocab::new();
    let mut put = |text: &str, priority: u8| {
        for word in words_of(text) {
            let held = vocab.entry(word).or_insert(priority);
            *held = (*held).max(priority);
        }
    };
    for (brand, lineage) in MODEL_LINEAGE.iter() {
        put(&brand.replace('-', " "), 3);
        for line in &lineage.lines {
            put(line, 3);
        }
    }
    for category in TAXONOMY.iter() {
        put(&category.name, 2);
        put(&category.name_vi, 2);
        for sub in &category.subcategories {
            for text in [&sub.name, &sub.name_vi].into_iter().chain(&sub.keywords) {
                put(text, 2);
            }
        }
    }
    for term in synonym_groups().iter().flatten() {
        put(term, 2);
    }
    vocab
}

/// Levenshtein with the swap of two neighbours as one edit. `max + 1` as soon as the distance is known to be above `max`.
/// Both words are ASCII: candidates and vocabulary.
fn osa_distance(a: &str, b: &str, max: usize) -> usize {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len().abs_diff(b.len()) > max {
        return max + 1;
    }
    let mut before: Vec<usize> = Vec::new();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i];
        let mut row_min = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(before[j - 2] + 1);
            }
            cur.push(v);
            row_min = row_min.min(v);
        }
        if row_min > max {
            return max + 1;
        }
        before = std::mem::replace(&mut prev, cur);
    }
    let distance = prev[b.len()];
    if distance > max { max + 1 } else { distance }
}

/// Only such a token may be corrected: `s24` is a model, not a typo.
fn is_candidate(token: &str) -> bool {
    token.len() >= 4 && token.bytes().all(|b| b.is_ascii_lowercase())
}

/// Each unknown token as its nearest known word: the smaller distance, then the higher priority, the shorter word, the
/// alphabet. None when nothing changed.
fn correct_tokens(tokens: &[String], vocab: &Vocab) -> Option<Vec<String>> {
    let mut changed = false;
    let out = tokens
        .iter()
        .map(|token| {
            if !is_candidate(token) || vocab.contains_key(token) {
                return token.clone();
            }
            let budget = if token.len() <= 5 { 1 } else { 2 };
            let best = vocab
                .iter()
                .filter(|(word, _)| {
                    word.as_bytes().first() == token.as_bytes().first()
                        && word.len().abs_diff(token.len()) <= budget
                })
                .filter_map(|(word, priority)| {
                    let distance = osa_distance(token, word, budget);
                    (distance <= budget).then_some((
                        distance,
                        std::cmp::Reverse(*priority),
                        word.len(),
                        word,
                    ))
                })
                .min();
            match best {
                Some((_, _, _, word)) => {
                    changed = true;
                    word.clone()
                }
                None => token.clone(),
            }
        })
        .collect();
    changed.then_some(out)
}

#[derive(Deserialize)]
struct SynonymFile {
    groups: Vec<SynonymTerms>,
}

#[derive(Deserialize)]
struct SynonymTerms {
    terms: Vec<String>,
}

/// Folded word to its one accented spelling among the taxonomy's names and keywords and the synonym file as written.
/// A word with two spellings, or also written without accents, has none.
static ACCENTED: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let mut texts: Vec<String> = Vec::new();
    for category in TAXONOMY.iter() {
        texts.extend([category.name.clone(), category.name_vi.clone()]);
        for sub in &category.subcategories {
            texts.extend([sub.name.clone(), sub.name_vi.clone()]);
            texts.extend(sub.keywords.iter().cloned());
        }
    }
    // Compiled in and read by a test.
    match serde_json::from_str::<SynonymFile>(include_str!(
        "../../../contract/search-synonyms.json"
    )) {
        Ok(file) => texts.extend(file.groups.into_iter().flat_map(|g| g.terms)),
        Err(error) => tracing::error!(%error, "search-synonyms.json"),
    }
    let mut forms: HashMap<String, HashSet<String>> = HashMap::new();
    match Regex::with_flags(r"[\p{L}\p{N}]+", "u") {
        Ok(word) => {
            for text in &texts {
                let text = to_lower_case(&nfc(text));
                for found in word.find_iter(&text) {
                    let w = &text[found.range()];
                    forms.entry(fold(w)).or_default().insert(w.to_owned());
                }
            }
        }
        Err(error) => tracing::error!(%error, "the pattern of a word"),
    }
    forms
        .into_iter()
        .filter(|(folded, set)| set.len() == 1 && !set.contains(folded))
        .filter_map(|(folded, set)| Some((folded, set.into_iter().next()?)))
        .collect()
});

async fn correct_with<F, Fut>(cache: &VocabCache, raw: &str, brands: F) -> Option<String>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<Vec<String>, String>>,
{
    // Word by word, so each folded token stays beside the word it came from.
    let composed = nfc(raw);
    let words: Vec<&str> = trim(&composed)
        .split(is_space)
        .filter(|w| !fold(w).is_empty())
        .collect();
    // A condition word ("second hand", "cũ") goes in as "", is never a candidate and comes back unchanged.
    let tokens: Vec<String> = words
        .iter()
        .zip(condition_word_mask(&words))
        .map(|(w, condition)| if condition { String::new() } else { fold(w) })
        .collect();
    if !tokens.iter().any(|t| is_candidate(t)) {
        return None;
    }
    let fixed = correct_tokens(&tokens, &*cache.vocab(brands).await)?;
    let shown: Vec<&str> = fixed
        .iter()
        .zip(&tokens)
        .zip(&words)
        .map(|((fixed, token), word)| {
            if fixed == token {
                word
            } else {
                ACCENTED.get(fixed).map_or(fixed.as_str(), String::as_str)
            }
        })
        .collect();
    Some(shown.join(" "))
}

/// The normalized names of the active brands among `slugs`.
async fn brand_names(db: &Db, slugs: Vec<String>) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT normalized FROM "Brand" WHERE status = 'active' AND slug = ANY($1)"#,
    )
    .bind(slugs)
    .fetch_all(db)
    .await
}

/// The live brands (`live_brands`, not `listingCount`: a sold-out brand would correct into another empty result).
async fn live_names(db: &Db, live: &LiveBrands) -> Result<Vec<String>, String> {
    let live = live.live_brand_counts().await.map_err(|e| e.to_string())?;
    brand_names(db, live.keys().cloned().collect())
        .await
        .map_err(|e| e.to_string())
}

/// The corrected query, or None when no word needed or found a correction. An untouched word comes back as typed; a
/// corrected one in its dictionary spelling where one is known, else folded.
pub async fn correct_query(
    db: &Db,
    live: &LiveBrands,
    vocab: &VocabCache,
    raw: &str,
) -> Option<String> {
    correct_with(vocab, raw, || live_names(db, live)).await
}

#[cfg(test)]
#[path = "spell_correct_tests.rs"]
mod tests;
