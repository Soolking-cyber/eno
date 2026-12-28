//! `src/lib/query-parse.ts`; unit `shared:lib#43`, note `shared-lib-43.md`.
//!
//! A year and a price typed into the search box become filters. ⛔ The browser runs the TypeScript: both must read a text alike.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::{
    number,
    text::{is_space, utf16_truncate},
};
use serde::Serialize;

use crate::fold::fold;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QueryFacetKind {
    Year,
    PriceMin,
    PriceMax,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct QueryFacet {
    pub kind: QueryFacetKind,
    pub value: f64,
    /// The words as they were typed.
    pub source: String,
    /// Said with a word such as "under", not guessed from a bare amount.
    pub explicit: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedQuery {
    /// What is left to search for.
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_max: Option<f64>,
    /// In the order of the text.
    pub facets: Vec<QueryFacet>,
}

/// UTF-16 units that are read.
const MAX_INPUT: usize = 200;
const MIN_PRICE_VND: f64 = 50_000.0;
const MAX_PRICE_VND: f64 = 100_000_000_000.0;
const MIN_YEAR: i32 = 1990;

const CEILING_WORDS: [&str; 6] = ["duoi", "under", "below", "<", "<=", "≤"];
const FLOOR_WORDS: [&str; 6] = ["tren", "over", "above", ">", ">=", "≥"];
/// A floor or an approximation before an amount: no ceiling is guessed from it.
const HINTS: [&str; 14] = [
    "tu", "from", "hon", "min", "khoang", "tam", "about", "around", "approx", "~", "truoc",
    "before", "after", "minimum",
];
const FLOOR_PHRASES_BEFORE: [[&str; 2]; 4] = [
    ["it", "nhat"],
    ["toi", "thieu"],
    ["at", "least"],
    ["starting", "at"],
];
const FLOOR_PHRASES_AFTER: [[&str; 2]; 5] = [
    ["tro", "len"],
    ["or", "more"],
    ["or", "newer"],
    ["or", "above"],
    ["toi", "thieu"],
];
const FLOOR_WORDS_AFTER: [&str; 2] = ["minimum", "min"];
const CEILING_PHRASES_AFTER: [[&str; 2]; 4] = [
    ["tro", "xuong"],
    ["or", "less"],
    ["or", "below"],
    ["or", "older"],
];
const MEASURE_UNITS: [&str; 40] = [
    "m2", "m²", "m3", "cm", "mm", "km", "ha", "inch", "in", "w", "kw", "wh", "kwh", "v", "a", "ah",
    "mah", "hz", "mhz", "ghz", "kg", "g", "l", "ml", "cc", "hp", "rpm", "gb", "tb", "mb", "px",
    "mp", "lm", "lumen", "lumens", "nit", "nits", "db", "psi", "bar",
];
const PPM: &str = "ppm";
const YEAR_WORDS: [&str; 2] = ["doi", "year"];
const CURRENCY_TAIL: [&str; 4] = ["dong", "vnd", "d", "₫"];
/// "2000k" is no price: 1000 and more is written another way.
const K_SHORTHAND_MAX: f64 = 1000.0;
const EDGE_PUNCTUATION: &str = ".\"'“”‘’(),;:!?/";

/// The words of a text, folded; a place outside it is empty, as `undefined` in TypeScript matches no word.
struct Words(Vec<String>);

impl Words {
    fn at(&self, at: usize) -> &str {
        self.0.get(at).map_or("", String::as_str)
    }

    fn before(&self, at: usize) -> &str {
        at.checked_sub(1).map_or("", |at| self.at(at))
    }

    fn phrase(&self, at: usize, phrases: &[[&str; 2]]) -> bool {
        phrases
            .iter()
            .any(|[a, b]| self.at(at) == *a && self.at(at + 1) == *b)
    }

    fn raises_floor(&self, at: usize) -> bool {
        FLOOR_WORDS_AFTER.contains(&self.at(at)) || self.phrase(at, &FLOOR_PHRASES_AFTER)
    }

    fn year_range(&self, at: usize) -> bool {
        self.raises_floor(at) || self.phrase(at, &CEILING_PHRASES_AFTER)
    }
}

fn is_measure(token: &str) -> bool {
    MEASURE_UNITS.contains(&token) || token == PPM
}

fn comparator_bound(token: &str) -> Option<QueryFacetKind> {
    if CEILING_WORDS.contains(&token) {
        Some(QueryFacetKind::PriceMax)
    } else if FLOOR_WORDS.contains(&token) {
        Some(QueryFacetKind::PriceMin)
    } else {
        None
    }
}

fn inference_blocked_by(token: &str) -> bool {
    comparator_bound(token).is_some() || HINTS.contains(&token)
}

/// What a unit multiplies by. The two words that every JavaScript object has are a unit there too, one that makes no number.
fn unit_factor(token: &str, comparator: bool) -> Option<f64> {
    match token {
        "k" | "nghin" | "ngan" | "thousand" => Some(1e3),
        "tr" | "trieu" | "million" => Some(1e6),
        "ty" | "ti" | "billion" => Some(1e9),
        "d" | "dong" | "vnd" | "₫" => Some(1.0),
        "constructor" | "__proto__" => Some(f64::NAN),
        "m" if comparator => Some(1e6),
        "b" if comparator => Some(1e9),
        _ => None,
    }
}

fn shorthand_refuses(unit: &str, n: f64) -> bool {
    unit == "k" && n >= K_SHORTHAND_MAX
}

struct Numeric {
    value: f64,
    /// Ends in `.000`: thousands of đồng.
    money_shaped: bool,
    separated: bool,
}

fn parse_numeric(token: &str) -> Option<Numeric> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let is_separator = |c: char| c == '.' || c == ',';
    let mut groups = token.split(is_separator);
    let first = groups.next()?;
    let rest: Vec<&str> = groups.collect();
    if !digits(first) || !rest.iter().all(|group| digits(group)) {
        return None;
    }
    if !rest.is_empty() && first.len() <= 3 && rest.iter().all(|group| group.len() == 3) {
        return Some(Numeric {
            value: number::from_text(&token.replace(is_separator, "")),
            money_shaped: rest.last() == Some(&"000"),
            separated: true,
        });
    }
    match rest.as_slice() {
        [] => {}
        [decimals] if decimals.len() <= 2 => {}
        _ => return None,
    }
    Some(Numeric {
        value: number::from_text(&token.replace(',', ".")),
        money_shaped: false,
        separated: false,
    })
}

/// "5tr", "300k": the number and the unit in one word.
fn split_glued(token: &str) -> Option<(Numeric, &str)> {
    let end = token.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))?;
    let (number, unit) = token.split_at(end);
    let is_unit = unit.chars().all(|c| c.is_ascii_lowercase() || c == '₫');
    (is_unit && number.starts_with(|c: char| c.is_ascii_digit()))
        .then(|| parse_numeric(number))?
        .map(|number| (number, unit))
}

/// "2.500 triệu": thousands or a decimal? Nobody can tell.
fn is_ambiguous(separated: bool, factor: f64) -> bool {
    separated && factor > 1.0
}

struct Amount {
    value: f64,
    consumed: usize,
    had_unit: bool,
    money_shaped: bool,
}

fn match_amount(words: &Words, at: usize, comparator: bool) -> Option<Amount> {
    let with_unit = |value: f64, consumed: usize| {
        let tail = usize::from(CURRENCY_TAIL.contains(&words.at(at + consumed)));
        Some(Amount {
            value,
            consumed: consumed + tail,
            had_unit: true,
            money_shaped: true,
        })
    };
    let here = words.at(at);
    if let Some((n, unit)) = split_glued(here) {
        let factor = unit_factor(unit, comparator)?;
        if shorthand_refuses(unit, n.value) || is_ambiguous(n.separated, factor) {
            return None;
        }
        return with_unit(n.value * factor, 1);
    }
    let n = parse_numeric(here)?;
    let next = words.at(at + 1);
    if !shorthand_refuses(next, n.value)
        && let Some(factor) = unit_factor(next, comparator)
        && !is_ambiguous(n.separated, factor)
    {
        return with_unit(n.value * factor, 2);
    }
    Some(Amount {
        value: n.value,
        consumed: 1,
        had_unit: false,
        money_shaped: n.money_shaped,
    })
}

fn price_in_range(value: f64) -> bool {
    (MIN_PRICE_VND..=MAX_PRICE_VND).contains(&value)
}

struct Found {
    facet: QueryFacet,
    at: usize,
    span: usize,
}

struct Reader<'a> {
    typed: &'a [String],
    taken: Vec<bool>,
    found: Vec<Found>,
}

impl Reader<'_> {
    fn has(&self, kind: QueryFacetKind) -> bool {
        self.found.iter().any(|f| f.facet.kind == kind)
    }

    fn add(&mut self, kind: QueryFacetKind, value: f64, at: usize, span: usize, explicit: bool) {
        for taken in self.taken.iter_mut().skip(at).take(span) {
            *taken = true;
        }
        let typed: Vec<&str> = self
            .typed
            .iter()
            .skip(at)
            .take(span)
            .map(String::as_str)
            .collect();
        self.found.push(Found {
            facet: QueryFacet {
                kind,
                value,
                source: typed.join(" "),
                explicit,
            },
            at,
            span,
        });
    }
}

/// `current_year` is that of the server's clock, which runs in UTC.
#[must_use]
pub fn parse_query(input: &str, current_year: i32) -> ParsedQuery {
    let typed = split_words(&utf16_truncate(input, MAX_INPUT));
    let is_edge = |c: char| EDGE_PUNCTUATION.contains(c);
    let words = Words(
        typed
            .iter()
            .map(|word| fold(word).trim_matches(is_edge).to_owned())
            .collect(),
    );
    let mut reader = Reader {
        typed: &typed,
        taken: vec![false; typed.len()],
        found: Vec::new(),
    };
    let year_of = |token: &str| {
        let four = token.len() == 4 && token.bytes().all(|b| b.is_ascii_digit());
        let year = token.parse().ok().filter(|_| four)?;
        (MIN_YEAR..=current_year + 1)
            .contains(&year)
            .then(|| f64::from(year))
    };

    // What is said in words comes first.
    let mut at = 0;
    while at < typed.len() {
        if let Some(bound) = comparator_bound(words.at(at))
            && !reader.has(bound)
            && let Some(amount) = match_amount(&words, at + 1, true)
            && price_in_range(amount.value)
        {
            let span = 1 + amount.consumed;
            reader.add(bound, number::round(amount.value), at, span, true);
            at += span;
            continue;
        }
        if YEAR_WORDS.contains(&words.at(at))
            && !reader.has(QueryFacetKind::Year)
            && let Some(year) = year_of(words.at(at + 1))
            && !inference_blocked_by(words.before(at))
            && !words.year_range(at + 2)
        {
            reader.add(QueryFacetKind::Year, year, at, 2, true);
            at += 1;
        }
        at += 1;
    }

    // Then a year or an amount that stands alone.
    let mut at = 0;
    while at < typed.len() {
        if reader.taken[at] {
            at += 1;
            continue;
        }
        let amount = match_amount(&words, at, false)
            .filter(|a| (a.had_unit || a.money_shaped) && price_in_range(a.value));
        let after = at + amount.as_ref().map_or(1, |a| a.consumed);
        let blocked = inference_blocked_by(words.before(at))
            || at
                .checked_sub(2)
                .is_some_and(|at| words.phrase(at, &FLOOR_PHRASES_BEFORE));
        let money = amount
            .filter(|_| !blocked && !is_measure(words.at(after)) && !words.raises_floor(after));
        let next = words.at(at + 1);
        let year_blocked = blocked
            || unit_factor(next, false).is_some()
            || is_measure(next)
            || words.year_range(at + 1)
            || YEAR_WORDS.contains(&words.before(at));
        if !reader.has(QueryFacetKind::Year)
            && let Some(year) = year_of(words.at(at))
            && !year_blocked
            && !money.as_ref().is_some_and(|m| m.had_unit)
        {
            reader.add(QueryFacetKind::Year, year, at, 1, false);
        } else if let Some(money) = money
            && !reader.has(QueryFacetKind::PriceMax)
        {
            let below = words.phrase(after, &CEILING_PHRASES_AFTER);
            let span = money.consumed + if below { 2 } else { 0 };
            reader.add(
                QueryFacetKind::PriceMax,
                number::round(money.value),
                at,
                span,
                false,
            );
            at += span;
            continue;
        }
        at += 1;
    }
    finish(reader)
}

fn finish(reader: Reader<'_>) -> ParsedQuery {
    let Reader {
        typed,
        mut taken,
        mut found,
    } = reader;
    let bound = |found: &[Found], kind| {
        let hit = found.iter().find(|f| f.facet.kind == kind)?;
        Some((hit.facet.value, hit.facet.explicit))
    };
    // A floor above the ceiling: the guessed one of the two goes, or both.
    if let Some((floor, floor_said)) = bound(&found, QueryFacetKind::PriceMin)
        && let Some((ceiling, ceiling_said)) = bound(&found, QueryFacetKind::PriceMax)
        && floor > ceiling
    {
        let one_guessed = floor_said != ceiling_said;
        found.retain(|f| {
            let keep = f.facet.kind == QueryFacetKind::Year || (one_guessed && f.facet.explicit);
            if !keep {
                for taken in taken.iter_mut().skip(f.at).take(f.span) {
                    *taken = false;
                }
            }
            keep
        });
    }
    found.sort_by_key(|f| f.at);
    let value = |kind| bound(&found, kind).map(|(value, _)| value);
    let left = typed.iter().zip(&taken).filter(|(_, taken)| !**taken);
    let left: Vec<&str> = left.map(|(word, _)| word.as_str()).collect();
    ParsedQuery {
        text: left.join(" "),
        year: value(QueryFacetKind::Year),
        price_min: value(QueryFacetKind::PriceMin),
        price_max: value(QueryFacetKind::PriceMax),
        facets: found.into_iter().map(|f| f.facet).collect(),
    }
}

/// At white space, and around each comparison sign.
fn split_words(text: &str) -> Vec<String> {
    let mut spaced = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, '<' | '>' | '≤' | '≥') {
            spaced.push(' ');
            spaced.push(c);
            if matches!(c, '<' | '>') {
                spaced.extend(chars.next_if_eq(&'='));
            }
            spaced.push(' ');
        } else {
            spaced.push(c);
        }
    }
    spaced
        .split(is_space)
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn as_typescript_reads_them() {
        let mut n = 0;
        let kept = include_str!("../tests/fixtures/shared-lib-3-queries.jsonl");
        for case in crate::affiliate_commission::tests::cases("queries", kept) {
            let year = case["now"].as_i64().unwrap().try_into().unwrap();
            let mut got =
                serde_json::to_value(parse_query(case["in"].as_str().unwrap(), year)).unwrap();
            got.as_object_mut().unwrap().retain(|_, v| !v.is_null());
            let want = &case["out"];
            let plain = |value: &serde_json::Value| -> serde_json::Value {
                serde_json::from_str(&js_compat::json::stringify(value).unwrap()).unwrap()
            };
            assert_eq!(plain(want), plain(&got), "{}", case["in"]);
            n += 1;
        }
        assert!(n > 400, "{n}");
    }

    /// The answer whole, as JSON: what TypeScript leaves out is left out.
    #[test]
    fn as_typescript_writes_them() {
        let kept = include_str!("../tests/fixtures/shared-lib-43-queries.jsonl");
        let all = crate::publish_guard::tests::cases("queries", kept);
        assert!(all.len() > 350, "{}", all.len());
        for case in all {
            let year = i32::try_from(case["now"].as_i64().unwrap()).unwrap();
            let got = parse_query(case["in"].as_str().unwrap(), year);
            // As JavaScript writes it: its numbers have no `.0`.
            let got = js_compat::json::stringify(&serde_json::to_value(got).unwrap()).unwrap();
            let got: serde_json::Value = serde_json::from_str(&got).unwrap();
            assert_eq!(got, case["out"], "{}", case["in"]);
        }
    }
}
