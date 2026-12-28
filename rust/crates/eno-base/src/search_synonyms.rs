//! `src/lib/search-synonyms.ts`; unit `shared:lib#49`, note `shared-lib-49.md`.
//!
//! The groups are `rust/contract/search-synonyms.json`, the export of `src/data/search-synonyms.json`; they are folded once. A unit is what
//! the query must match once.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use js_compat::text::{is_space, nfc, to_lower_case, trim};
use regress::Regex;
use serde::Deserialize;

use crate::fold::fold;

/// One thing a query asks for: `terms[0]` is what the reader typed, the rest are its synonyms.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchUnit {
    pub terms: Vec<String>,
    pub synonym: bool,
    /// How many leading terms count as typed (the word and its English singulars); `None` is 1.
    pub typed: Option<usize>,
    /// The unit names a city: how `Listing.city` spells it.
    pub cities: Option<&'static [String]>,
}

impl SearchUnit {
    fn plain(term: String) -> Self {
        Self {
            terms: vec![term],
            synonym: false,
            typed: None,
            cities: None,
        }
    }
}

#[derive(Deserialize)]
struct File {
    groups: Vec<Group>,
}

#[derive(Deserialize)]
struct Group {
    terms: Vec<String>,
    #[serde(rename = "alsoTyped", default)]
    also_typed: Vec<String>,
    city: Option<Vec<String>>,
    #[serde(rename = "notCity")]
    not_city: Option<Vec<String>>,
}

#[derive(Default)]
struct Tables {
    /// Folded, de-duplicated groups, `terms` in file order.
    groups: Vec<Vec<String>>,
    /// Folded term to its group; the first group keeps a term listed twice.
    group_of: HashMap<String, usize>,
    city_terms: HashSet<String>,
    /// By group, as `groups`.
    cities: Vec<Option<Vec<String>>>,
    not_city: Vec<Vec<String>>,
    /// The longest group term, in words.
    max_words: usize,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    // The file is compiled in and a test counts its groups, so a text that does not read cannot ship.
    let file: File = serde_json::from_str(include_str!("../../../contract/search-synonyms.json"))
        .unwrap_or(File { groups: Vec::new() });
    let mut t = Tables {
        max_words: 1,
        ..Tables::default()
    };
    for g in &file.groups {
        let mut seen = HashSet::new();
        let terms: Vec<String> = g
            .terms
            .iter()
            .map(|w| fold(w))
            .filter(|w| !w.is_empty() && seen.insert(w.clone()))
            .collect();
        t.groups.push(terms);
    }
    for (i, group) in t.groups.iter().enumerate() {
        for term in group {
            t.group_of.entry(term.clone()).or_insert(i);
        }
    }
    for (i, g) in file.groups.into_iter().enumerate() {
        for w in &g.also_typed {
            t.group_of.entry(fold(w)).or_insert(i);
        }
        if g.city.is_some() {
            for w in g.terms.iter().chain(&g.also_typed) {
                t.city_terms.insert(fold(w));
            }
        }
        t.cities.push(g.city);
        t.not_city.push(
            g.not_city
                .unwrap_or_default()
                .iter()
                .map(|p| to_lower_case(&nfc(p)))
                .collect(),
        );
    }
    t.max_words = t
        .group_of
        .keys()
        .map(|k| k.split(' ').count())
        .max()
        .unwrap_or(1)
        .max(1);
    t
});

/// `SYNONYM_GROUPS`.
pub fn synonym_groups() -> &'static [Vec<String>] {
    &TABLES.groups
}

/// `s.trim().split(/\s+/).filter(Boolean)`.
pub(crate) fn words(s: &str) -> Vec<&str> {
    trim(s).split(is_space).filter(|w| !w.is_empty()).collect()
}

/// A city is told from its look-alikes by the words as typed (`notCity`).
fn names_city<S: AsRef<str>>(typed: &[S], group: usize) -> bool {
    let joined: Vec<&str> = typed.iter().map(AsRef::as_ref).collect();
    let mut from = to_lower_case(&nfc(&joined.join(" ")));
    from.push(' ');
    !TABLES.not_city.get(group).is_some_and(|phrases| {
        phrases.iter().any(|p| {
            from.strip_prefix(p.as_str())
                .is_some_and(|r| r.starts_with(' '))
        })
    })
}

static NOT_LETTER_EDGES: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"^[^\p{L}\d]+|[^\p{L}\d]+$", "gu").ok());

/// For each word of a query split on whitespace, whether it is part of a city's name.
pub fn city_word_mask(w: &[&str]) -> Vec<bool> {
    let typed: Vec<String> = w
        .iter()
        .map(|word| {
            let word = nfc(word);
            match NOT_LETTER_EDGES.as_ref() {
                Some(re) => re.replace_all(&word, ""),
                None => word,
            }
        })
        .collect();
    let bare: Vec<String> = typed.iter().map(|word| fold(word)).collect();
    let mut mask = vec![false; w.len()];
    let mut i = 0;
    while i < w.len() {
        let len = (1..=TABLES.max_words.min(w.len() - i))
            .rev()
            .find(|&n| {
                let run = bare.get(i..i + n).unwrap_or_default().join(" ");
                TABLES.city_terms.contains(&run)
                    && TABLES
                        .group_of
                        .get(&run)
                        .is_some_and(|&g| names_city(typed.get(i..).unwrap_or_default(), g))
            })
            .unwrap_or(0);
        for m in mask.iter_mut().skip(i).take(len) {
            *m = true;
        }
        i += len.max(1);
    }
    mask
}

const NOT_PLURAL: [&str; 18] = [
    "lens",
    "news",
    "series",
    "species",
    "canvas",
    "atlas",
    "gas",
    "yes",
    "ios",
    "macos",
    "chaos",
    "physics",
    "maths",
    "mathematics",
    "thanks",
    "always",
    "perhaps",
    "whereas",
];

/// The singular forms a folded token may stand for, most likely first; empty when it is not an English plural.
pub fn singulars_of(t: &str) -> Vec<String> {
    let plural = t.len() >= 4
        && t.bytes().all(|b| b.is_ascii_lowercase())
        && t.ends_with('s')
        && !["us", "is", "ss"].iter().any(|end| t.ends_with(end))
        && !NOT_PLURAL.contains(&t);
    if !plural {
        return Vec::new();
    }
    let cut = |n: usize| t.get(..t.len() - n).unwrap_or_default().to_owned();
    let out = if ["ches", "shes", "xes", "sses", "zes"]
        .iter()
        .any(|end| t.ends_with(end))
    {
        vec![cut(2)]
    } else if t.ends_with("ies") {
        vec![cut(1), cut(3) + "y"]
    } else {
        vec![cut(1)]
    };
    out.into_iter().filter(|s| s.len() >= 3).collect()
}

/// Folded tokens to units: longest run first, left to right. `typed` is the same tokens before folding.
pub fn units_for(f: &[String], typed: &[String]) -> Vec<SearchUnit> {
    let tables: &'static Tables = &TABLES;
    let mut units = Vec::new();
    let mut i = 0;
    while i < f.len() {
        let mut matched = 0;
        for len in (1..=tables.max_words.min(f.len() - i)).rev() {
            let Some((last, head)) = f.get(i..i + len).and_then(<[String]>::split_last) else {
                continue;
            };
            let run = f.get(i..i + len).unwrap_or_default().join(" ");
            let singulars: Vec<String> = singulars_of(last)
                .into_iter()
                .map(|s| {
                    let mut w: Vec<&str> = head.iter().map(String::as_str).collect();
                    w.push(&s);
                    w.join(" ")
                })
                .collect();
            let Some(&g) = std::iter::once(&run)
                .chain(&singulars)
                .find_map(|c| tables.group_of.get(c))
            else {
                continue;
            };
            let cities = tables.cities.get(g).and_then(Option::as_deref);
            let group = tables.groups.get(g).map(Vec::as_slice).unwrap_or_default();
            units.push(
                if cities.is_some() && !names_city(typed.get(i..).unwrap_or_default(), g) {
                    SearchUnit::plain(run)
                } else if singulars.is_empty() {
                    let mut terms = vec![run.clone()];
                    terms.extend(group.iter().filter(|t| **t != run).cloned());
                    SearchUnit {
                        terms,
                        synonym: true,
                        typed: None,
                        cities,
                    }
                } else {
                    let mut terms = vec![run];
                    terms.extend(singulars);
                    let lead = terms.len();
                    let rest: Vec<String> = group
                        .iter()
                        .filter(|t| !terms.contains(t))
                        .cloned()
                        .collect();
                    terms.extend(rest);
                    SearchUnit {
                        terms,
                        synonym: true,
                        typed: Some(lead),
                        cities: None,
                    }
                },
            );
            matched = len;
            break;
        }
        if matched > 0 {
            i += matched;
            continue;
        }
        if let Some(token) = f.get(i) {
            let singulars = singulars_of(token);
            let mut unit = SearchUnit::plain(token.clone());
            if !singulars.is_empty() {
                unit.synonym = true;
                unit.typed = Some(1 + singulars.len());
                unit.terms.extend(singulars);
            }
            units.push(unit);
        }
        i += 1;
    }
    units
}

/// What kind of listing the words ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentType {
    Rent,
    Sell,
    Job,
}

use IntentType::{Job, Rent, Sell};

/// Longest phrases first; the first match wins.
const INTENT_PHRASES: &[(&[&str], IntentType)] = &[
    (&["for", "rent"], Rent),
    (&["to", "rent"], Rent),
    (&["for", "lease"], Rent),
    (&["cho", "thuê"], Rent),
    (&["for", "sale"], Sell),
    (&["cần", "bán"], Sell),
    (&["việc", "làm"], Job),
    (&["tuyển", "dụng"], Job),
    (&["thuê"], Rent),
    (&["rent"], Rent),
    (&["rental"], Rent),
    (&["rentals"], Rent),
    (&["job"], Job),
    (&["jobs"], Job),
    (&["hiring"], Job),
    (&["сниму"], Rent),
    (&["снять"], Rent),
    (&["снимать"], Rent),
    (&["аренда"], Rent),
    (&["аренду"], Rent),
    (&["арендовать"], Rent),
    (&["аренды"], Rent),
    (&["куплю"], Sell),
    (&["купить"], Sell),
    (&["работа"], Job),
    (&["работу"], Job),
    (&["вакансия"], Job),
    (&["вакансии"], Job),
];

/// Words that only say someone is looking.
const FILLER_PHRASES: &[&[&str]] = &[
    &["i", "am", "looking", "for"],
    &["i'm", "looking", "for"],
    &["looking", "for"],
    &["searching", "for"],
    &["i", "need"],
    &["i", "want"],
    &["ищу"],
    &["ищем"],
    &["хочу"],
    &["нужна"],
    &["нужен"],
    &["нужно"],
];

const CONDITION_PHRASES: &[&[&str]] = &[
    &["đã", "qua", "sử", "dụng"],
    &["second", "hand"],
    &["pre", "owned"],
    &["đồ", "cũ"],
    &["second-hand"],
    &["secondhand"],
    &["pre-owned"],
    &["preowned"],
    &["used"],
    &["cũ"],
];

/// `EDGE_PUNCT`: punctuation a typed word may carry at either end.
fn without_edge_punct(w: &str) -> &str {
    w.trim_start_matches(['(', '"', '\'', '“', '‘', '['])
        .trim_end_matches([')', '"', '\'', '”', '’', ']', '.', ',', '!', '?', ';', ':'])
}

/// Whether `phrase` stands at `at`.
fn stands(bare: &[String], at: usize, phrase: &[&str]) -> bool {
    bare.get(at..at + phrase.len())
        .is_some_and(|w| w.iter().zip(phrase).all(|(a, b)| a == b))
}

/// Which words are intent or filler words, and the one type they ask for.
pub fn intent_word_mask(w: &[&str]) -> (Vec<bool>, Option<IntentType>) {
    let bare: Vec<String> = w
        .iter()
        .map(|word| without_edge_punct(&to_lower_case(&nfc(word)).replace('’', "'")).to_owned())
        .collect();
    let mut mask = vec![false; w.len()];
    let mut types: Vec<IntentType> = Vec::new();
    let mut i = 0;
    while i < w.len() {
        let hit = INTENT_PHRASES.iter().find(|(p, _)| stands(&bare, i, p));
        let run = match hit {
            Some((p, kind)) => {
                if !types.contains(kind) {
                    types.push(*kind);
                }
                Some(p.len())
            }
            None => FILLER_PHRASES
                .iter()
                .find(|p| stands(&bare, i, p))
                .map(|p| {
                    // "looking for sale": the "for" belongs to "for sale", which chooses the type.
                    let last = i + p.len() - 1;
                    let shared = p.len() > 1
                        && INTENT_PHRASES
                            .iter()
                            .any(|(q, _)| q.len() > 1 && stands(&bare, last, q));
                    p.len() - usize::from(shared)
                }),
        };
        match run {
            Some(n) => {
                for m in mask.iter_mut().skip(i).take(n) {
                    *m = true;
                }
                i += n;
            }
            None => i += 1,
        }
    }
    if types.is_empty() && !mask.iter().all(|m| *m) {
        return (mask, None);
    }
    match types.as_slice() {
        [kind] => (mask, Some(*kind)),
        _ => (vec![false; w.len()], None),
    }
}

/// The words `mask` does not mark, joined by one space.
fn unmarked(w: &[&str], mask: &[bool]) -> String {
    w.iter()
        .zip(mask)
        .filter(|(_, m)| !**m)
        .map(|(word, _)| *word)
        .collect::<Vec<_>>()
        .join(" ")
}

/// `splitIntentWords`: (rest, type, used).
pub fn split_intent_words(raw: &str) -> (String, Option<IntentType>, bool) {
    let composed = nfc(raw);
    let w = words(&composed);
    let (mask, kind) = intent_word_mask(&w);
    if !mask.contains(&true) {
        return (raw.to_owned(), None, false);
    }
    (unmarked(&w, &mask), kind, true)
}

/// Which words belong to a condition phrase ("second hand", "cũ").
pub fn condition_word_mask(w: &[&str]) -> Vec<bool> {
    let bare: Vec<String> = w
        .iter()
        .map(|word| without_edge_punct(&to_lower_case(&nfc(word))).to_owned())
        .collect();
    let mut mask = vec![false; w.len()];
    let mut i = 0;
    while i < w.len() {
        match CONDITION_PHRASES.iter().find(|p| stands(&bare, i, p)) {
            Some(p) => {
                for m in mask.iter_mut().skip(i).take(p.len()) {
                    *m = true;
                }
                i += p.len();
            }
            None => i += 1,
        }
    }
    mask
}

/// `splitConditionWords`: (rest, used). `rest` is empty when the query was only condition words.
pub fn split_condition_words(raw: &str) -> (String, bool) {
    let composed = nfc(raw);
    let w = words(&composed);
    let mask = condition_word_mask(&w);
    if !mask.contains(&true) {
        return (raw.to_owned(), false);
    }
    (unmarked(&w, &mask), true)
}
