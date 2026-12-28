//! `src/lib/price-fallback.ts`; unit `shared:lib#40`, note `shared-lib-40.md`.
//!
//! The key of the one other market band, for goods with no model: the shelf, or the shelf and one facet's value. Why each shelf is
//! or is not listed is written at length in the TypeScript.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::taxonomy::facets_for;
use js_compat::text;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FallbackMapRow {
    pub cat: String,
    pub sub: String,
    pub facet: Option<String>,
    pub val: Option<String>,
    pub pattern: Option<String>,
}

/// `PriceStat."brandSlug"` of every fallback row; no brand's slug can be it.
pub const FALLBACK_BRAND_KEY: &str = "*";

/// `PriceStat.model` of a shelf-alone fallback row.
pub const FALLBACK_SHELF_MODEL: &str = "*";

/// How many different sellers a fallback band needs.
pub const FALLBACK_MIN_SELLERS: i64 = 3;

/// Never a fallback band here, whatever [`FALLBACK_FACET`] says.
pub const FALLBACK_NEVER_CATEGORIES: [&str; 6] = [
    "rentals",
    "jobs",
    "services",
    "teachers",
    "property",
    "tickets-travel",
];

/// `category/subcategory` and the one facet that is part of its key, `None` for the shelf alone. The order is that of the rows.
pub const FALLBACK_FACET: [(&str, Option<&str>); 26] = [
    ("furniture-appliances/sofa-seating", Some("material")),
    ("furniture-appliances/tables-desks", Some("material")),
    ("furniture-appliances/beds-mattresses", Some("material")),
    ("furniture-appliances/storage", Some("material")),
    ("baby-kids/toys", Some("ageRange")),
    ("baby-kids/kids-clothing", Some("ageRange")),
    ("baby-kids/strollers-seats", None),
    ("baby-kids/kids-shoes", None),
    ("baby-kids/maternity", None),
    ("fashion-beauty/womens", None),
    ("fashion-beauty/mens", None),
    ("fashion-beauty/shoes", None),
    ("fashion-beauty/bags", None),
    ("sports/sports-shoes", Some("sport")),
    ("sports/racket-ball", Some("sport")),
    ("sports/sportswear", None),
    ("books-stationery/literature", Some("bookLanguage")),
    ("books-stationery/self-help-business", Some("bookLanguage")),
    ("books-stationery/childrens-books", Some("bookLanguage")),
    ("books-stationery/textbooks-exam", Some("bookLanguage")),
    (
        "books-stationery/languages-dictionaries",
        Some("bookLanguage"),
    ),
    ("books-stationery/comics-manga", Some("bookLanguage")),
    ("books-stationery/books-other", Some("bookLanguage")),
    ("electronics/tv-monitors", Some("screenSize")),
    ("electronics/keyboards-mice", Some("deviceKind")),
    ("electronics/power-banks", Some("capacity")),
];

/// What `fallbackFacetFor` answers: `undefined`, `null` or a facet's key.
#[derive(Clone, Debug, PartialEq)]
pub enum Fallback {
    None,
    Shelf,
    Facet(&'static str),
}

/// `Listing.attributes` as stored, or a form's facet values.
#[derive(Clone, Debug, PartialEq)]
pub enum Attrs<'a> {
    Stored(&'a str),
    Form(&'a Map<String, Value>),
}

/// The fallback rule of a shelf.
#[must_use]
pub fn fallback_facet_for(cat: Option<&str>, sub: Option<&str>) -> Fallback {
    let category = text::trim(cat.unwrap_or_default());
    let sub = text::trim(sub.unwrap_or_default());
    if category.is_empty() || sub.is_empty() || FALLBACK_NEVER_CATEGORIES.contains(&category) {
        return Fallback::None;
    }
    let key = format!("{category}/{sub}");
    match FALLBACK_FACET.iter().find(|(shelf, _)| *shelf == key) {
        None => Fallback::None,
        Some((_, None)) => Fallback::Shelf,
        Some((_, Some(facet))) => Fallback::Facet(facet),
    }
}

/// The taxonomy's values of a facet on a shelf: the only values a key may carry.
#[must_use]
pub fn fallback_facet_values(cat: &str, sub: &str, key: &str) -> Vec<String> {
    facets_for(text::trim(cat), Some(text::trim(sub)))
        .into_iter()
        .find(|facet| facet.key == key)
        .map(|facet| facet.options.into_iter().map(|o| o.value).collect())
        .unwrap_or_default()
}

/// The pattern that reads a facet out of the stored text, the same string in Postgres and here.
#[must_use]
pub fn facet_value_pattern(key: &str) -> String {
    format!("\"{key}\":\"([^\"]*)\"")
}

/// A facet's value. A key that makes no valid pattern (no facet has one; JavaScript would throw) reads as nothing.
#[must_use]
pub fn read_facet_value(a: Option<Attrs<'_>>, key: &str) -> Option<String> {
    match a? {
        Attrs::Stored(stored) => {
            let pattern = regress::Regex::new(&facet_value_pattern(key)).ok()?;
            let group = pattern.find(stored)?.group(1)?;
            stored.get(group).map(str::to_owned)
        }
        Attrs::Form(form) => form.get(key).and_then(Value::as_str).map(str::to_owned),
    }
}

/// `PriceStat.model` of a listing's fallback band, or `None` when it has none.
#[must_use]
pub fn fallback_band_key(
    cat: Option<&str>,
    sub: Option<&str>,
    a: Option<Attrs<'_>>,
) -> Option<String> {
    let facet = match fallback_facet_for(cat, sub) {
        Fallback::None => return None,
        Fallback::Shelf => return Some(FALLBACK_SHELF_MODEL.to_owned()),
        Fallback::Facet(facet) => facet,
    };
    let value = read_facet_value(a, facet).filter(|value| !value.is_empty())?;
    fallback_facet_values(cat.unwrap_or_default(), sub.unwrap_or_default(), facet)
        .contains(&value)
        .then(|| format!("{facet}={value}"))
}

/// The nightly statement's allow-map: a shelf-alone shelf once, a facet shelf once per value of the taxonomy.
#[must_use]
pub fn fallback_map_rows() -> Vec<FallbackMapRow> {
    let mut rows: Vec<FallbackMapRow> = Vec::new();
    for (shelf, facet) in FALLBACK_FACET {
        let Some((cat, sub)) = shelf.split_once('/') else {
            continue;
        };
        if fallback_facet_for(Some(cat), Some(sub)) == Fallback::None {
            continue;
        }
        let row = |facet: Option<&str>, val: Option<String>| FallbackMapRow {
            cat: cat.to_owned(),
            sub: sub.to_owned(),
            facet: facet.map(str::to_owned),
            val,
            pattern: facet.map(facet_value_pattern),
        };
        let Some(facet) = facet else {
            rows.push(row(None, None));
            continue;
        };
        let mut seen: Vec<String> = Vec::new();
        for value in fallback_facet_values(cat, sub, facet) {
            if !seen.contains(&value) {
                seen.push(value.clone());
                rows.push(row(Some(facet), Some(value)));
            }
        }
    }
    rows
}

#[cfg(test)]
#[path = "price_fallback_tests.rs"]
mod tests;
