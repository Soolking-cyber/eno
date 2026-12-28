//! `src/lib/search-match.ts`; unit `shared:lib#49`, note `shared-lib-49.md`.
//!
//! The text predicate of a search, as a tree the caller writes into its WHERE: every `Like` is a case-sensitive `LIKE` with a bound value
//! (`%v%`, `v%`, `%v`) on `Listing.searchText` or `Listing.city`, and `%`, `_` and `\` in `v` are NOT escaped, as Prisma does not.
//! Others also import `WORD_BOUNDARY`.

use std::sync::LazyLock;

use js_compat::text::{is_space, trim, utf16_len};
use regress::Regex;

use crate::fold::fold;
use crate::search_synonyms::{SearchUnit, units_for, words};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Col {
    SearchText,
    City,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Contains,
    StartsWith,
    EndsWith,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pred {
    Like { col: Col, op: Op, v: String },
    And(Vec<Pred>),
    Or(Vec<Pred>),
    Not(Box<Pred>),
}

/// The characters that start a word inside the folded `searchText`.
pub const WORD_BOUNDARY: [&str; 7] = [" ", "-", "/", "(", ",", ".", "&"];

/// What may follow a whole word in `searchText`.
pub const WORD_END: [&str; 11] = [" ", "-", "/", ")", ",", ".", "&", ":", ";", "!", "?"];

pub const EXCLUDE_MAX: usize = 5;

fn like(op: Op, v: impl Into<String>) -> Pred {
    Pred::Like {
        col: Col::SearchText,
        op,
        v: v.into(),
    }
}

/// `searchText` has `t` at a word start. The plain `contains` leads so that a row without the term costs one LIKE.
pub fn word_start(t: &str) -> Pred {
    let mut any = vec![like(Op::StartsWith, t)];
    any.extend(
        WORD_BOUNDARY
            .iter()
            .map(|b| like(Op::Contains, format!("{b}{t}"))),
    );
    Pred::And(vec![like(Op::Contains, t), Pred::Or(any)])
}

/// `searchText` has `t` at a word start and at a word end.
pub fn whole_word(t: &str) -> Pred {
    let mut any = vec![like(Op::EndsWith, t)];
    any.extend(
        WORD_END
            .iter()
            .map(|b| like(Op::Contains, format!("{t}{b}"))),
    );
    Pred::And(vec![word_start(t), Pred::Or(any)])
}

/// A word start for a short token or a phrase, a substring for a single word of 4+ characters (`tokenClause`).
pub fn token_clause(t: &str) -> Pred {
    if utf16_len(t) <= 3 || t.contains(' ') {
        word_start(t)
    } else {
        like(Op::Contains, t)
    }
}

fn clause(terms: &[String], typed: Option<usize>, cities: &[String]) -> Pred {
    if let ([only], []) = (terms, cities) {
        return token_clause(only);
    }
    let city = cities.iter().map(|c| Pred::Like {
        col: Col::City,
        op: Op::Contains,
        v: c.clone(),
    });
    let text = terms.iter().enumerate().map(|(i, t)| {
        if i == 0 {
            token_clause(t)
        } else if i < typed.unwrap_or(1) {
            whole_word(t)
        } else {
            word_start(t)
        }
    });
    Pred::Or(city.chain(text).collect())
}

/// One unit: its token, or any of its synonym terms, or its city.
pub fn unit_clause(u: &SearchUnit) -> Pred {
    clause(&u.terms, u.typed, u.cities.unwrap_or_default())
}

/// A full stop or comma after a word is the keyboard's, not the word's.
pub fn without_end_punctuation(t: &str) -> &str {
    t.trim_end_matches(['.', ',', '!', '?', ';', ':'])
}

/// `s.trim().split(/\s+/)`, which is `[""]` for a blank text.
fn split_words(s: &str) -> Vec<&str> {
    let s = trim(s);
    if s.is_empty() {
        vec![""]
    } else {
        s.split(is_space).filter(|w| !w.is_empty()).collect()
    }
}

/// The units a folded query searches for: its first six tokens of 2+ characters, grouped by synonyms. `typed` is the query before fold.
pub fn search_units(folded: &str, typed: Option<&str>) -> Vec<SearchUnit> {
    let raw = split_words(typed.unwrap_or(folded));
    let folded = split_words(folded);
    let same = raw.len() == folded.len();
    let (tokens, as_typed): (Vec<String>, Vec<String>) = folded
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let written = if same { raw.get(i).unwrap_or(t) } else { t };
            (without_end_punctuation(t), without_end_punctuation(written))
        })
        .filter(|(t, _)| utf16_len(t) >= 2)
        .take(6)
        .map(|(t, w)| (t.to_owned(), w.to_owned()))
        .unzip();
    units_for(&tokens, &as_typed)
}

/// The clauses a query ANDs together.
pub fn text_clauses(folded: &str, typed: Option<&str>) -> Vec<Pred> {
    let units = search_units(folded, typed);
    if !units.is_empty() {
        return units.iter().map(unit_clause).collect();
    }
    if folded.is_empty() {
        Vec::new()
    } else {
        vec![like(Op::Contains, folded)]
    }
}

/// The feed's text filter: every unit, or any unit when `loose` (which reads a city from the text only).
pub fn text_predicate(folded: &str, loose: bool, typed: Option<&str>) -> Option<Pred> {
    let units = search_units(folded, typed);
    if units.is_empty() {
        return (!folded.is_empty()).then(|| like(Op::Contains, folded));
    }
    Some(if loose {
        Pred::Or(
            units
                .iter()
                .map(|u| clause(&u.terms, u.typed, &[]))
                .collect(),
        )
    } else {
        Pred::And(units.iter().map(unit_clause).collect())
    })
}

/// A dash before a bare number or percentage is a discount or a minus.
static MINUS_NUMBER: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^-+[\d.,]+%?$").ok());
static NOT_WORD_EDGES: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$", "gu").ok());

/// The query without its `-word` tokens, and those words folded.
pub fn split_exclusions(raw: &str) -> (String, Vec<String>) {
    let mut keep = Vec::new();
    let mut excluded: Vec<String> = Vec::new();
    let mut any = false;
    for w in words(raw) {
        let minus = MINUS_NUMBER.as_ref().is_some_and(|re| re.find(w).is_some());
        if utf16_len(w) > 1 && w.starts_with('-') && !minus {
            any = true;
            let t = fold(w.trim_start_matches('-'));
            let t = match NOT_WORD_EDGES.as_ref() {
                Some(re) => re.replace_all(&t, ""),
                None => t,
            };
            if utf16_len(&t) >= 2 && excluded.len() < EXCLUDE_MAX && !excluded.contains(&t) {
                excluded.push(t);
            }
        } else {
            keep.push(w);
        }
    }
    let rest = if any { keep.join(" ") } else { raw.to_owned() };
    (rest, excluded)
}

/// Every excluded word out; `None` when there is none.
pub fn exclusion_predicate(ex: &[String]) -> Option<Pred> {
    (!ex.is_empty()).then(|| {
        Pred::And(
            ex.iter()
                .map(|t| Pred::Not(Box::new(word_start(t))))
                .collect(),
        )
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::search_synonyms as s;

    fn enc(p: &Pred) -> String {
        let list = |v: &[Pred]| v.iter().map(enc).collect::<Vec<_>>().join(" ");
        match p {
            Pred::And(v) => format!("&({})", list(v)),
            Pred::Or(v) => format!("|({})", list(v)),
            Pred::Not(p) => format!("!({})", enc(p)),
            Pred::Like { col, op, v } => {
                let col = match col {
                    Col::City => "c",
                    Col::SearchText => "t",
                };
                let op = match op {
                    Op::Contains => "~",
                    Op::StartsWith => "^",
                    Op::EndsWith => "$",
                };
                format!("{col}{op}{}", json!(v))
            }
        }
    }

    fn opt(p: Option<Pred>) -> Value {
        json!(p.as_ref().map_or_else(|| "-".to_owned(), enc))
    }

    fn units(u: Vec<SearchUnit>) -> Value {
        u.iter()
            .map(|u| json!([u.terms, u.synonym, u.typed, u.cities]))
            .collect()
    }

    fn kind(k: Option<s::IntentType>) -> Value {
        json!(k.map(|k| match k {
            s::IntentType::Rent => "rent",
            s::IntentType::Sell => "sell",
            s::IntentType::Job => "job",
        }))
    }

    fn strings(v: &Value) -> Vec<String> {
        v.as_array()
            .into_iter()
            .flatten()
            .map(|s| s.as_str().unwrap_or_default().to_owned())
            .collect()
    }

    fn answer(f: &str, a: &Value) -> Value {
        let text = a.as_str().unwrap_or_default();
        let at = |i: usize| a.get(i).and_then(Value::as_str);
        let first = at(0).unwrap_or_default();
        let owned = strings(a);
        let w: Vec<&str> = owned.iter().map(String::as_str).collect();
        match f {
            "fold" => json!(fold(text)),
            "units" => units(search_units(first, at(1))),
            "clauses" => text_clauses(first, at(1)).iter().map(enc).collect(),
            "pred" => {
                let loose = a.get(1).and_then(Value::as_bool).unwrap_or_default();
                opt(text_predicate(first, loose, at(2)))
            }
            "excl" => {
                let (rest, excluded) = split_exclusions(text);
                json!({ "rest": rest, "excluded": excluded })
            }
            "exclp" => opt(exclusion_predicate(&owned)),
            "intent" => {
                let (rest, k, used) = s::split_intent_words(text);
                json!([rest, kind(k), used])
            }
            "cond" => json!(s::split_condition_words(text)),
            "city" => json!(s::city_word_mask(&w)),
            "imask" => {
                let (mask, k) = s::intent_word_mask(&w);
                json!({ "mask": mask, "type": kind(k) })
            }
            "cmask" => json!(s::condition_word_mask(&w)),
            "groups" => json!(s::synonym_groups()),
            "sing" => json!(s::singulars_of(text)),
            "ws" => json!(enc(&word_start(text))),
            "ww" => json!(enc(&whole_word(text))),
            "tok" => json!(enc(&token_clause(text))),
            "end" => json!(without_end_punctuation(text)),
            _ => json!("unknown case"),
        }
    }

    /// What Bun answered (`w/shared-lib-49/oracle/search.ts`). `ENO_SEARCH_CASES=<file>` runs the full recording.
    #[test]
    fn answers_as_the_typescript_does() {
        let recorded = std::env::var("ENO_SEARCH_CASES").map_or_else(
            |_| {
                [
                    include_str!("../tests/fixtures/shared-lib-49.jsonl"),
                    include_str!("../tests/fixtures/shared-lib-49-more.jsonl"),
                ]
                .concat()
            },
            |path| std::fs::read_to_string(path).unwrap_or_default(),
        );
        let (mut run, mut wrong) = (0, Vec::new());
        for line in recorded.split('\n').filter(|l| !l.is_empty()) {
            let case: Value = js_compat::json::parse(line).unwrap_or_default();
            let f = case["f"].as_str().unwrap_or_default();
            let got = answer(f, &case["a"]);
            run += 1;
            if got != case["r"] {
                wrong.push(format!("{f} {} want {} got {got}", case["a"], case["r"]));
            }
        }
        println!("compared {run}, different {}", wrong.len());
        wrong.truncate(15);
        assert!(run > 300 && wrong.is_empty(), "{run} {}", wrong.join("\n"));
        assert_eq!(s::synonym_groups().len(), 19);
    }
}
