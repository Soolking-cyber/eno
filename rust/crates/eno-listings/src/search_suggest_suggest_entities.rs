//! `src/app/api/search/suggest/suggest-entities.ts`; unit `area:search#1`, note `area-search-1.md`.
//!
//! The typeahead's brands, product lines and scoped row, and the live-listing filter of the search routes.
#![warn(unused, clippy::all, clippy::todo)]

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use eno_base::fold::fold;
use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_base::search_synonyms::{condition_word_mask, synonym_groups};
use eno_base::taxonomy::{TAXONOMY, is_visa_product_slot, subcategories_for};
use eno_base::text_relevance::{ParsedQuery, word_start};
use eno_core::cx::Cx;
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{DbError, DbTime};
use futures_util::future::{FutureExt, Shared};
use indexmap::IndexMap;
use js_compat::order::{Collation, LocaleOrder};
use js_compat::text::{is_space, nfc, to_lower_case, trim, utf16_len};
use js_compat::url::{Query, encode_component};
use regress::Regex;
use serde::Serialize;
use tokio::sync::{Semaphore, oneshot};
use tokio::time::Instant;

use crate::feed_query::{FeedOptions, Feeds};
use crate::keyword_rank::Rankable;
use crate::model_pages::MODEL_LINEAGE;
use crate::question::Mark;
use crate::search_suggest_aisle_db::{SCOPE_MAX_IN_FLIGHT, count_aisles, is_statement_timeout};

// ---- the SQL of a filter ----

/// `{ verified: true, status: 'active', AND: rest }`.
#[must_use]
pub fn live_with(rest: Vec<ListingWhere>) -> ListingWhere {
    ListingWhere::And(vec![
        ListingWhere::Is(Column::Verified, Test::Equals(Scalar::Flag(true))),
        ListingWhere::Is(
            Column::Status,
            Test::Equals(Scalar::Text("active".to_owned())),
        ),
        ListingWhere::And(rest),
    ])
}

// ---- brands ----

/// Below this many matching listings a product line or an aisle is not offered.
const ENTITY_MIN: i64 = 3;

/// A brand whose matching key can be ranked.
pub trait BrandKeyed {
    fn slug(&self) -> &str;
    fn normalized(&self) -> &str;
}

/// `rankBrands` with the default `take` of 2: the names that start with the key first, then the most live listings.
pub fn brand_rank<B: BrandKeyed>(
    mut rows: Vec<B>,
    key: &str,
    live: &HashMap<String, i64>,
) -> Vec<B> {
    let count = |b: &B| live.get(b.slug()).copied().unwrap_or(0);
    let inside = |b: &B| !b.normalized().starts_with(key);
    rows.sort_by(|a, b| {
        inside(a)
            .cmp(&inside(b))
            .then_with(|| count(b).cmp(&count(a)))
    });
    rows.truncate(2);
    rows
}

// ---- product lines ----

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LineCandidate {
    pub brand: String,
    pub line: String,
}

/// `s.replace(/\s+/g, ' ')`.
fn one_spaced(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if !is_space(c) {
            out.push(c);
        } else if !in_space {
            out.push(' ');
        }
        in_space = is_space(c);
    }
    out
}

/// A line's matching form: accents kept.
#[must_use]
pub fn line_key(value: &str) -> String {
    trim(&one_spaced(&to_lower_case(&nfc(value)))).to_owned()
}

/// The lines the typed words may mean, `max` at most.
#[must_use]
pub fn line_candidates(value: &str, max: usize) -> Vec<LineCandidate> {
    let q = line_key(value);
    if q.chars().count() < 3 {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (brand, lineage) in MODEL_LINEAGE.iter() {
        for line in &lineage.lines {
            let key = line_key(line);
            let full = key == q || q.strip_prefix(&key).is_some_and(|r| r.starts_with(' '));
            if full || key.starts_with(&q) {
                hits.push((full, utf16_len(&key), line, brand));
            }
        }
    }
    let order = LocaleOrder::new(Collation::Default);
    let by_name = |a: &str, b: &str| -> Ordering {
        order
            .as_ref()
            .map_or_else(|| a.cmp(b), |order| order.compare(a, b))
    };
    hits.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| by_name(a.2, b.2))
            .then_with(|| by_name(a.3, b.3))
    });
    hits.into_iter()
        .take(max)
        .map(|(_, _, line, brand)| LineCandidate {
            brand: brand.clone(),
            line: line.clone(),
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineStats {
    pub brand_name: String,
    /// The category most of the line's listings are in.
    pub category_id: String,
    pub count: i64,
}

// ---- the memos ----

/// A read that is under way or done; a read that died is `Err` for all who wait.
type Read<T> = Shared<oneshot::Receiver<Result<T, ()>>>;

/// The reads of a memo, each with its start.
type Entries<K, T> = Arc<Mutex<IndexMap<K, (Instant, Read<T>)>>>;

/// `lineCache` and `scopeCache`: oldest inserted out first.
#[derive(Debug)]
struct Memo<K, T> {
    entries: Entries<K, T>,
    ttl: Duration,
}

const CACHE_MAX: usize = 500;
const LINE_TTL: Duration = Duration::from_secs(5 * 60);
const SCOPE_TTL: Duration = Duration::from_secs(60);
/// A memo is filled after its request has left; longer than the longest statement may run.
const FILL_LIMIT: Duration = Duration::from_secs(40);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes the key out again unless the read succeeded.
struct Forget<K: Hash + Eq, T> {
    entries: Entries<K, T>,
    key: Option<K>,
}

impl<K: Hash + Eq, T> Drop for Forget<K, T> {
    fn drop(&mut self) {
        if let Some(key) = &self.key {
            lock(&self.entries).shift_remove(key);
        }
    }
}

impl<K, T> Memo<K, T>
where
    K: Hash + Eq + Clone + Send + 'static,
    T: Clone + Send + Sync + 'static,
{
    fn new(ttl: Duration) -> Self {
        Self {
            entries: Arc::default(),
            ttl,
        }
    }

    fn hit(&self, key: &K) -> Option<Read<T>> {
        let entries = lock(&self.entries);
        let (at, read) = entries.get(key)?;
        (at.elapsed() < self.ttl).then(|| read.clone())
    }

    fn put(&self, key: K, read: Read<T>) {
        let mut entries = lock(&self.entries);
        entries.retain(|_, (at, _)| at.elapsed() < self.ttl);
        if entries.len() >= CACHE_MAX {
            entries.shift_remove_index(0);
        }
        entries.insert(key, (Instant::now(), read));
    }

    /// Starts `work` in a task of its own and remembers it under `key`.
    fn start<F>(&self, cx: &Cx, key: K, work: F) -> Read<T>
    where
        F: Future<Output = Result<T, ()>> + Send + 'static,
    {
        let (send, receive) = oneshot::channel();
        let read = receive.shared();
        self.put(key.clone(), read.clone());
        let mut forget = Forget {
            entries: Arc::clone(&self.entries),
            key: Some(key),
        };
        cx.db
            .spawn_tracked("search-suggest memo", FILL_LIMIT, async move {
                let answer = work.await;
                if answer.is_ok() {
                    forget.key = None;
                }
                drop(forget);
                // Nobody need be waiting.
                let _ = send.send(answer);
            });
        read
    }
}

/// Waits for a read; a read that died or failed is `None`.
pub async fn settled<T: Clone>(
    read: impl Future<Output = Result<Result<T, ()>, oneshot::error::RecvError>>,
) -> Option<T> {
    read.await.ok().and_then(Result::ok)
}

/// The process memory of the entity rows.
#[derive(Debug)]
pub struct Entities {
    lines: Memo<String, Option<LineStats>>,
    scopes: Memo<Mark, Vec<ScopeGroup>>,
    aisle: Arc<Semaphore>,
}

impl Default for Entities {
    fn default() -> Self {
        Self {
            lines: Memo::new(LINE_TTL),
            scopes: Memo::new(SCOPE_TTL),
            aisle: Arc::new(Semaphore::new(SCOPE_MAX_IN_FLIGHT)),
        }
    }
}

/// The count of one line over `filter` and its brand's name; None when there is no row to show.
///
/// # Errors
/// The database fails.
pub async fn read_line(
    cx: &Cx,
    filter: &ListingWhere,
    brand: &str,
) -> Result<Option<LineStats>, DbError> {
    let mut q =
        QueryBuilder::<Postgres>::new(r#"SELECT l."categoryId", count(*) FROM "Listing" l WHERE "#);
    filter.push_sql(&mut q, "l");
    q.push(r#" GROUP BY l."categoryId" ORDER BY count(l."categoryId") DESC, l."categoryId""#);
    let groups: Vec<(String, i64)> = q.build_query_as().fetch_all(&cx.db).await?;
    let found: Option<(String, String)> =
        sqlx::query_as(r#"SELECT name, status FROM "Brand" WHERE slug = $1"#)
            .bind(brand)
            .fetch_optional(&cx.db)
            .await?;
    let count = groups.iter().map(|g| g.1).sum();
    let (Some((category_id, _)), Some((brand_name, status))) = (groups.into_iter().next(), found)
    else {
        return Ok(None);
    };
    Ok(
        (status == "active" && count >= ENTITY_MIN).then_some(LineStats {
            brand_name,
            category_id,
            count,
        }),
    )
}

/// `lineStats`' read: the feed's own filter for `brand` and `line`, so the count is what the link returns.
async fn line_read(cx: Cx, feeds: Feeds, c: LineCandidate) -> Result<Option<LineStats>, ()> {
    let params = Query::parse(&format!(
        "brand={}&line={}",
        encode_component(&c.brand),
        encode_component(&c.line)
    ));
    let filters = feeds
        .build_feed_filters(None, &params, &FeedOptions::at(DbTime::now()))
        .await
        .map_err(|error| tracing::error!(%error, "[suggest] a line has no filter"))?;
    read_line(&cx, &filters.all(), &c.brand)
        .await
        .map_err(|error| tracing::error!(%error, "[suggest] a line was not counted"))
}

impl Entities {
    /// `lineStats`, one place of `places` held while it reads.
    pub fn line_stats(
        &self,
        cx: &Cx,
        feeds: &Feeds,
        c: &LineCandidate,
        places: Arc<Semaphore>,
    ) -> Read<Option<LineStats>> {
        let key = format!("{}|{}", c.brand, c.line);
        if let Some(read) = self.lines.hit(&key) {
            return read;
        }
        let (of, feeds, c) = (cx.clone(), feeds.clone(), c.clone());
        self.lines.start(cx, key, async move {
            let _place = places.acquire().await.map_err(|_| ())?;
            line_read(of, feeds, c).await
        })
    }

    /// `scopeGroups`: the aisle counts of `filter`. None when two counts are under way already.
    pub fn scope_groups(&self, cx: &Cx, filter: &ListingWhere) -> Option<Read<Vec<ScopeGroup>>> {
        let key = Mark::of(filter);
        if let Some(read) = self.scopes.hit(&key) {
            return Some(read);
        }
        let place = Arc::clone(&self.aisle).try_acquire_owned().ok()?;
        let (db, of) = (cx.db.clone(), filter.clone());
        Some(self.scopes.start(cx, key, async move {
            let _place = place;
            match count_aisles(&db, of).await {
                Ok(groups) => Ok(groups),
                // A count over its budget is an answer, and is remembered as no row.
                Err(error) if is_statement_timeout(&error) => Ok(Vec::new()),
                Err(error) => {
                    tracing::error!(%error, "prisma:error [typeahead aisle count]");
                    Err(())
                }
            }
        }))
    }
}

// ---- the scoped row ----

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeRow {
    pub category: String,
    pub subcategory: String,
    pub category_name: String,
    pub category_name_vi: String,
    pub sub_name: String,
    pub sub_name_vi: String,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeGroup {
    pub category_id: String,
    pub subcategory_slug: Option<String>,
    pub count: i64,
}

/// What [`pick_scope`] may know beside the counts.
#[derive(Clone, Debug, Default)]
pub struct PickOpts<'a> {
    pub q: Option<&'a str>,
    pub evidence: Option<&'a IndexMap<String, u32>>,
    pub marked: bool,
    pub top_categories: &'a [&'a str],
}

#[derive(Clone, Debug)]
pub struct Cat {
    pub slug: String,
    pub name: String,
    pub name_vi: String,
}

const SCOPE_SHARE: f64 = 0.4;

static KNOWN_WORDS: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let mut words = HashSet::new();
    let mut put = |s: &str| {
        let w = trim(&to_lower_case(&nfc(s))).to_owned();
        if !w.is_empty() && !w.chars().any(is_space) {
            words.insert(w);
        }
    };
    for cat in TAXONOMY.iter() {
        put(&cat.name);
        put(&cat.name_vi);
        for sub in &cat.subcategories {
            put(&sub.name);
            put(&sub.name_vi);
            sub.keywords.iter().for_each(|k| put(k));
        }
    }
    for group in synonym_groups() {
        group.iter().for_each(|term| put(term));
    }
    words
});

/// True when the last word is one a person has finished: three letters, a digit, a catalogue word or a condition word.
#[must_use]
pub fn scope_query_ready(value: &str) -> bool {
    let lower = to_lower_case(&nfc(value));
    let words: Vec<&str> = lower.split(is_space).filter(|w| !w.is_empty()).collect();
    let last = words.last().copied().unwrap_or("");
    utf16_len(&fold(last)) >= 3
        || last.chars().any(|c| c.is_ascii_digit())
        || KNOWN_WORDS.contains(last)
        || condition_word_mask(&words).last().copied().unwrap_or(false)
}

/// The typed word carries marks that `fold` takes away.
#[must_use]
pub fn has_marks(value: &str) -> bool {
    let t = line_key(value);
    fold(&t) != t
}

static LETTER_OR_NUMBER: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"[\p{L}\p{N}]", "u").ok());

/// `typed` stands at a word start of `text`, marks kept.
fn marked_word_start(text: &str, typed: &str) -> bool {
    if text.is_empty() || typed.is_empty() {
        return false;
    }
    let hay = to_lower_case(&nfc(text));
    let needle = to_lower_case(&nfc(typed));
    let starts_word = |at: usize| {
        hay.get(..at)
            .and_then(|before| before.chars().next_back())
            // TypeScript looks at one UTF-16 unit: half of a pair is no letter.
            .is_none_or(|c| {
                c.len_utf16() == 2
                    || !LETTER_OR_NUMBER
                        .as_ref()
                        .is_some_and(|r| r.find(c.encode_utf8(&mut [0; 4])).is_some())
            })
    };
    hay.char_indices().any(|(at, _)| {
        hay.get(at..).is_some_and(|rest| rest.starts_with(&needle)) && starts_word(at)
    })
}

/// For each `category|aisle`, how many candidate rows name every word of the query in a title.
pub fn aisle_evidence<R: Rankable>(rows: &[R], query: &ParsedQuery) -> IndexMap<String, u32> {
    let mut hits = IndexMap::new();
    if query.units.is_empty() {
        return hits;
    }
    for row in rows {
        let text = row.relevance();
        let Some(aisle) = text.subcategory_slug.as_deref().filter(|s| !s.is_empty()) else {
            continue;
        };
        let title = fold(&text.title);
        let title_vi = fold(text.title_vi.as_deref().unwrap_or(""));
        let named = query.units.iter().enumerate().all(|(i, unit)| {
            let typed = query.typed.get(i).map_or("", String::as_str);
            let marked = has_marks(typed);
            if marked
                && (marked_word_start(&text.title, typed)
                    || marked_word_start(text.title_vi.as_deref().unwrap_or(""), typed))
            {
                return true;
            }
            let without = marked.then(|| fold(typed));
            unit.terms
                .iter()
                .filter(|t| without.as_ref() != Some(*t))
                .any(|t| word_start(&title, t) || word_start(&title_vi, t))
        });
        if named {
            *hits
                .entry(format!("{}|{aisle}", text.category.slug))
                .or_insert(0) += 1;
        }
    }
    hits
}

/// The one aisle the row offers, if any.
#[must_use]
pub fn pick_scope(
    groups: &[ScopeGroup],
    categories_by_id: &HashMap<String, Cat>,
    opts: &PickOpts<'_>,
) -> Option<ScopeRow> {
    if opts.q.is_some_and(|q| !scope_query_ready(q)) {
        return None;
    }
    let total: i64 = groups.iter().map(|g| g.count).sum();
    let named: u64 = opts
        .evidence
        .map_or(0, |e| e.values().map(|&n| u64::from(n)).sum());
    if opts.evidence.is_some() && opts.marked && named == 0 {
        return None;
    }
    let hits_of = |g: &ScopeGroup| {
        let slug = categories_by_id.get(&g.category_id).map(|c| &c.slug);
        match (opts.evidence, slug, &g.subcategory_slug) {
            (Some(evidence), Some(slug), Some(sub)) => {
                evidence.get(&format!("{slug}|{sub}")).copied().unwrap_or(0)
            }
            _ => 0,
        }
    };
    let mut ordered: Vec<&ScopeGroup> = groups.iter().collect();
    if named > 0 {
        ordered.sort_by_key(|g| std::cmp::Reverse(hits_of(g)));
    }
    ordered.into_iter().find_map(|g| {
        let aisle = g.subcategory_slug.as_deref().filter(|s| !s.is_empty())?;
        // Both are whole numbers far below 2^53.
        if g.count < ENTITY_MIN || (g.count as f64) < total as f64 * SCOPE_SHARE {
            return None;
        }
        if named > 0 && hits_of(g) == 0 {
            return None;
        }
        let cat = categories_by_id.get(&g.category_id)?;
        if is_visa_product_slot(&cat.slug, Some(aisle)) {
            return None;
        }
        if !opts.top_categories.is_empty() && !opts.top_categories.contains(&cat.slug.as_str()) {
            return None;
        }
        let sub = subcategories_for(&cat.slug)
            .iter()
            .find(|s| s.slug == aisle)?;
        Some(ScopeRow {
            category: cat.slug.clone(),
            subcategory: sub.slug.clone(),
            category_name: cat.name.clone(),
            category_name_vi: cat.name_vi.clone(),
            sub_name: sub.name.clone(),
            sub_name_vi: sub.name_vi.clone(),
            count: g.count,
        })
    })
}

#[cfg(test)]
#[path = "search_suggest_suggest_entities_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;
