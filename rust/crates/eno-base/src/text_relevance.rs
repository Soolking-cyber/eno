//! `src/lib/text-relevance.ts`; unit `shared:lib#58`, note `shared-lib-58.md`.
//!
//! Lexical relevance of the keyword search path, computed from the row's title, model, brand and category. Pure.
//! Others also import `MODEL_QUALIFIERS`.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use js_compat::text::{nfc, to_lower_case, trim, utf16_len};
use regress::Regex;
use serde::Serialize;

use crate::fold::fold;
use crate::search_match::{search_units, without_end_punctuation};
use crate::search_synonyms::{SearchUnit, words};
use crate::taxonomy::TAXONOMY;

// The weights, per unit. MAX_PER_UNIT is the most one unit can earn (3 + 1 + 2 + 1.5).
const TITLE: f64 = 3.0;
const TITLE_START: f64 = 1.0;
const MODEL_BRAND: f64 = 2.0;
const CATEGORY: f64 = 1.5;
const DESC_ONLY: f64 = 0.3;
const SYNONYM_FACTOR: f64 = 0.8;
const PHRASE_BONUS: f64 = 0.1;
const MAX_PER_UNIT: f64 = 7.5;

#[derive(Clone, Debug)]
pub struct CategoryRef {
    pub slug: String,
    pub name: String,
    pub name_vi: String,
}

#[derive(Clone, Debug)]
pub struct RelevanceRow {
    pub title: String,
    pub title_vi: Option<String>,
    pub model: Option<String>,
    pub brand_slug: Option<String>,
    pub subcategory_slug: Option<String>,
    pub category: CategoryRef,
}

/// `typed[i]` is unit i's own words as the reader typed them (accents kept, lowercased, NFC).
#[derive(Clone, Debug)]
pub struct ParsedQuery {
    pub units: Vec<SearchUnit>,
    pub phrase: String,
    pub typed: Vec<String>,
}

/// `Title`: every unit is named by the row. `Aside`: at least one is only corroborated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MatchClass {
    Title,
    Aside,
}

#[derive(Clone, Debug)]
pub struct RowScore {
    pub relevance: f64,
    pub strong: bool,
    pub match_class: MatchClass,
}

/// A folded word to the slugs it names, in the order the taxonomy names them.
type Intent = HashMap<String, Vec<&'static str>>;

fn add(map: &mut Intent, key: &str, slug: &'static str) {
    let k = fold(key);
    if k.is_empty() {
        return;
    }
    let slugs = map.entry(k).or_default();
    if !slugs.contains(&slug) {
        slugs.push(slug);
    }
}

/// Built from the taxonomy. They feed ranking only, never recall.
struct Intents {
    sub: Intent,
    cat: Intent,
    /// `category|subcategory` to that aisle's own names, folded: the names only, never the keywords.
    aisle_names: HashMap<String, [String; 2]>,
}

static INTENTS: LazyLock<Intents> = LazyLock::new(|| {
    let mut out = Intents {
        sub: Intent::new(),
        cat: Intent::new(),
        aisle_names: HashMap::new(),
    };
    let taxonomy: &'static [crate::taxonomy::CategoryDef] = *TAXONOMY;
    for cat in taxonomy {
        add(&mut out.cat, &cat.name, &cat.slug);
        add(&mut out.cat, &cat.name_vi, &cat.slug);
        for sub in &cat.subcategories {
            for k in sub.keywords.iter().chain([&sub.name, &sub.name_vi]) {
                add(&mut out.sub, k, &sub.slug);
            }
            out.aisle_names.insert(
                format!("{}|{}", cat.slug, sub.slug),
                [fold(&sub.name), fold(&sub.name_vi)],
            );
        }
    }
    out
});

/// The subcategories a folded term names (possibly none). The term is not folded here.
pub fn subcategory_intent(term: &str) -> &'static [&'static str] {
    INTENTS.sub.get(term).map_or(&[], Vec::as_slice)
}

/// The query's units and the phrase they spell.
pub fn parse_search_query(q: &str) -> ParsedQuery {
    let units = search_units(&fold(q), Some(q));
    // The same tokens again, each beside the word it was folded from: (as written, folded).
    let kept: Vec<(String, String)> = words(q)
        .into_iter()
        .map(without_end_punctuation)
        .map(|raw| (to_lower_case(&nfc(raw)), fold(raw)))
        .filter(|(_, folded)| utf16_len(folded) >= 2)
        .take(6)
        .collect();
    let mut typed = Vec::with_capacity(units.len());
    let mut i = 0;
    for u in &units {
        let n = u.terms.first().map_or(1, |t| t.split(' ').count());
        let own: Vec<&str> = kept.iter().skip(i).take(n).map(|k| k.0.as_str()).collect();
        typed.push(own.join(" "));
        i += n;
    }
    let phrase = if units.len() >= 2 {
        kept.iter()
            .map(|k| k.1.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        String::new()
    };
    ParsedQuery {
        units,
        phrase,
        typed,
    }
}

/// `term` begins a word of the folded `hay`: it stands at the start, or after anything but `a-z0-9`.
pub fn word_start(hay: &str, term: &str) -> bool {
    let (hay, term) = (hay.as_bytes(), term.as_bytes());
    if hay.is_empty() || term.is_empty() {
        return false;
    }
    // Every start position, overlapping ones too.
    hay.windows(term.len()).enumerate().any(|(at, w)| {
        w == term
            && at
                .checked_sub(1)
                .and_then(|p| hay.get(p))
                .is_none_or(|b| !(b.is_ascii_lowercase() || b.is_ascii_digit()))
    })
}

struct Folded {
    title: String,
    title_vi: String,
    model: String,
    brand: String,
    category_text: String,
}

fn fold_row(row: &RelevanceRow) -> Folded {
    Folded {
        title: fold(&row.title),
        title_vi: fold(row.title_vi.as_deref().unwrap_or("")),
        model: fold(row.model.as_deref().unwrap_or("")),
        brand: row.brand_slug.as_deref().unwrap_or("").replace('-', " "),
        category_text: fold(&format!("{} {}", row.category.name, row.category.name_vi)),
    }
}

/// Evidence for one term, and whether the row names it (title, model, brand, or the very name of its aisle).
fn term_weight(f: &Folded, row: &RelevanceRow, term: &str) -> (f64, bool) {
    let mut t = 0.0;
    if word_start(&f.title, term) || word_start(&f.title_vi, term) {
        t = TITLE;
        if f.title.starts_with(term) || f.title_vi.starts_with(term) {
            t += TITLE_START;
        }
    }
    let m = if word_start(&f.model, term) || (!f.brand.is_empty() && f.brand.starts_with(term)) {
        MODEL_BRAND
    } else {
        0.0
    };
    let sub = row.subcategory_slug.as_deref();
    let filed = sub.is_some_and(|s| subcategory_intent(term).contains(&s));
    let named_category = INTENTS
        .cat
        .get(term)
        .is_some_and(|s| s.contains(&row.category.slug.as_str()));
    let c = if filed || named_category || word_start(&f.category_text, term) {
        CATEGORY
    } else {
        0.0
    };
    // An empty slug is kept as a slug here, as `!= null` does.
    let aisle_named = sub.is_some_and(|s| {
        INTENTS
            .aisle_names
            .get(&format!("{}|{s}", row.category.slug))
            .is_some_and(|names| names.iter().any(|n| n == term))
    });
    (t + m + c, t + m > 0.0 || aisle_named)
}

/// How well a row answers the query, in [0, 1], and whether every unit found evidence (`strong`).
pub fn score_row(r: &RelevanceRow, q: &ParsedQuery) -> RowScore {
    if q.units.is_empty() {
        return RowScore {
            relevance: 0.0,
            strong: false,
            match_class: MatchClass::Aside,
        };
    }
    let f = fold_row(r);
    let mut sum = 0.0;
    let mut strong = true;
    let mut named = true;
    for u in &q.units {
        let mut best = 0.0;
        let mut own = false;
        for (i, term) in u.terms.iter().enumerate() {
            let (weight, names) = term_weight(&f, r, term);
            // A typed word's singular scores as typed.
            let w = weight
                * if i < u.typed.unwrap_or(1) {
                    1.0
                } else {
                    SYNONYM_FACTOR
                };
            if w > best {
                best = w;
            }
            own |= names;
        }
        named &= own;
        if best > 0.0 {
            sum += best;
        } else {
            sum += DESC_ONLY;
            strong = false;
        }
    }
    let n = q.units.len();
    let spelled = n >= 2
        && !q.phrase.is_empty()
        && (f.title.contains(&q.phrase) || f.title_vi.contains(&q.phrase));
    let bonus = if spelled { PHRASE_BONUS } else { 0.0 };
    #[expect(clippy::cast_precision_loss, reason = "a query has at most six units")]
    let max = MAX_PER_UNIT * n as f64;
    RowScore {
        relevance: f64::min(1.0, sum / max + bonus),
        strong,
        match_class: if named {
            MatchClass::Title
        } else {
            MatchClass::Aside
        },
    }
}

/// A title with a qualifier the query lacks names another model ("15 Pro" is not "15 Pro Max"). It orders, never filters.
pub const MODEL_QUALIFIERS: [&str; 7] = ["max", "plus", "mini", "ultra", "pro", "lite", "se"];

/// `SPEC_WORD`: a size, a capacity or a room count. `None` only if it does not compile, and a test says it does.
static SPEC_WORD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^\d+(?:[.,]\d+)?(?:gb|tb|mb|mah|wh|w|hz|inch|in|mm|cm|m2|kg|g|ml|cc|km|k|pn|br)$")
        .ok()
});

/// The words of a text: what `split(/[^\p{L}\p{N}]+/u)` leaves.
static WORD: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"[\p{L}\p{N}]+", "u").ok());

pub fn is_spec_word(w: &str) -> bool {
    SPEC_WORD.as_ref().is_some_and(|re| re.find(w).is_some())
}

/// The qualifiers one word carries, read on the word as written too: "sẽ" folds to "se" and is not SE.
fn qualifiers_of<'a>(written: &str, folded: &'a str) -> Vec<&'a str> {
    match folded {
        "promax" => vec!["pro", "max"],
        "se" if written == "se" => vec!["se"],
        "se" => Vec::new(),
        _ if MODEL_QUALIFIERS.contains(&folded) => vec![folded],
        _ => Vec::new(),
    }
}

/// Each word of `s` as written (lowercased, NFC) and folded.
fn words_of(s: &str) -> Vec<(String, String)> {
    let s = to_lower_case(&nfc(s));
    WORD.as_ref().map_or_else(Vec::new, |re| {
        re.find_iter(&s)
            .filter_map(|m| s.get(m.range()))
            .map(|w| (w.to_owned(), fold(w)))
            .collect()
    })
}

/// The query's model anchors and the qualifiers it names.
#[derive(Clone, Debug)]
pub struct ModelContext {
    pub anchors: HashSet<String>,
    pub qualifiers: HashSet<String>,
}

/// From the query as typed (accents kept or not).
pub fn model_context(q: &str) -> ModelContext {
    let mut out = ModelContext {
        anchors: HashSet::new(),
        qualifiers: HashSet::new(),
    };
    for (w, k) in words_of(q) {
        let qs = qualifiers_of(&w, &k);
        out.qualifiers.extend(qs.iter().map(|q| (*q).to_owned()));
        let model = k.bytes().any(|b| b.is_ascii_digit()) && !is_spec_word(&k);
        if model || !qs.is_empty() {
            out.anchors.insert(k);
        }
    }
    out
}

/// The query's own words, as the ranker parsed them.
pub fn query_model_context(q: &ParsedQuery) -> ModelContext {
    let typed = q.typed.join(" ");
    let typed = trim(&typed);
    if !typed.is_empty() {
        return model_context(typed);
    }
    let folded: Vec<&str> = q
        .units
        .iter()
        .map(|u| u.terms.first().map_or("", String::as_str))
        .collect();
    model_context(&folded.join(" "))
}

/// A title carries a model qualifier the query lacks, right after the model the query names.
pub fn extra_qualifier(title: &str, c: &ModelContext) -> bool {
    if c.anchors.is_empty() || title.is_empty() {
        return false;
    }
    let mut anchored = false;
    for (w, k) in words_of(title) {
        let qs = qualifiers_of(&w, &k);
        if qs.is_empty() {
            anchored = c.anchors.contains(&k);
        } else {
            if anchored && qs.iter().any(|q| !c.qualifiers.contains(*q)) {
                return true;
            }
            anchored = anchored || c.anchors.contains(&k);
        }
    }
    false
}

/// [`extra_qualifier`] over a row's own titles: either language naming another model is enough.
pub fn row_extra_qualifier(title: &str, title_vi: Option<&str>, c: &ModelContext) -> bool {
    extra_qualifier(title, c) || extra_qualifier(title_vi.unwrap_or(""), c)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn cases(text: &str) -> impl Iterator<Item = Value> {
        text.lines().map(|l| serde_json::from_str(l).unwrap())
    }

    fn s(v: &Value) -> &str {
        v.as_str().unwrap()
    }

    fn opt(v: &Value) -> Option<String> {
        v.as_str().map(str::to_owned)
    }

    fn sorted(set: &HashSet<String>) -> Vec<&str> {
        let mut v: Vec<&str> = set.iter().map(String::as_str).collect();
        v.sort_unstable();
        v
    }

    fn context_json(c: &ModelContext) -> Value {
        json!([sorted(&c.anchors), sorted(&c.qualifiers)])
    }

    #[test]
    fn the_patterns_compile() {
        assert!(SPEC_WORD.is_some() && WORD.is_some());
        assert!(is_spec_word("256gb") && is_spec_word("2,5kg") && !is_spec_word("s24"));
    }

    #[test]
    fn intents_are_typescripts() {
        let mut n = 0;
        for case in cases(include_str!(
            "../tests/fixtures/text-relevance-intent.jsonl"
        )) {
            assert_eq!(json!(subcategory_intent(s(&case[0]))), case[1], "{case}");
            n += 1;
        }
        assert!(n > 300, "{n}");
    }

    #[test]
    fn queries_as_typescript() {
        let mut n = 0;
        for case in cases(include_str!("../tests/fixtures/text-relevance-query.jsonl")) {
            let q = s(&case["q"]);
            let p = parse_search_query(q);
            let units: Vec<Value> = p
                .units
                .iter()
                .map(|u| json!([u.terms, u.synonym, u.typed, u.cities]))
                .collect();
            assert_eq!(json!(units), case["units"], "{q:?}");
            assert_eq!(p.phrase, s(&case["phrase"]), "{q:?}");
            assert_eq!(json!(p.typed), case["typed"], "{q:?}");
            assert_eq!(context_json(&model_context(q)), case["ctx"], "{q:?}");
            assert_eq!(
                context_json(&query_model_context(&p)),
                case["qctx"],
                "{q:?}"
            );
            n += 1;
        }
        assert!(n > 150, "{n}");
    }

    #[test]
    fn scores_as_typescript() {
        let mut lines = cases(include_str!("../tests/fixtures/text-relevance-score.jsonl"));
        let head = lines.next().unwrap();
        let rows: Vec<RelevanceRow> = head["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| RelevanceRow {
                title: s(&r["title"]).to_owned(),
                title_vi: opt(&r["titleVi"]),
                model: opt(&r["model"]),
                brand_slug: opt(&r["brandSlug"]),
                subcategory_slug: opt(&r["subcategorySlug"]),
                category: CategoryRef {
                    slug: s(&r["category"]["slug"]).to_owned(),
                    name: s(&r["category"]["name"]).to_owned(),
                    name_vi: s(&r["category"]["nameVi"]).to_owned(),
                },
            })
            .collect();
        let mut n = 0;
        for case in lines {
            let p = parse_search_query(s(&case[0]));
            let want = case[1].as_array().unwrap();
            assert_eq!(want.len(), rows.len());
            for (row, want) in rows.iter().zip(want) {
                let got = score_row(row, &p);
                let got = (
                    got.relevance,
                    got.strong,
                    serde_json::to_value(got.match_class).unwrap(),
                );
                let want = (
                    want[0].as_f64().unwrap(),
                    want[1].as_i64() == Some(1),
                    json!(if want[2].as_i64() == Some(1) {
                        "title"
                    } else {
                        "aside"
                    }),
                );
                assert_eq!(got, want, "{} / {}", case[0], row.title);
                n += 1;
            }
        }
        assert!(n > 1000, "{n}");
    }

    #[test]
    fn word_starts_and_qualifiers_as_typescript() {
        let mut n = 0;
        for case in cases(include_str!("../tests/fixtures/text-relevance-words.jsonl")) {
            match s(&case[0]) {
                "w" => assert_eq!(word_start(s(&case[1]), s(&case[2])), case[3], "{case}"),
                "s" => assert_eq!(is_spec_word(s(&case[1])), case[2], "{case}"),
                _ => {
                    let c = model_context(s(&case[2]));
                    assert_eq!(extra_qualifier(s(&case[1]), &c), case[3], "{case}");
                    assert_eq!(row_extra_qualifier("x", Some(s(&case[1])), &c), case[3]);
                    assert_eq!(row_extra_qualifier(s(&case[1]), None, &c), case[3]);
                }
            }
            n += 1;
        }
        assert!(n > 500, "{n}");
    }
}
