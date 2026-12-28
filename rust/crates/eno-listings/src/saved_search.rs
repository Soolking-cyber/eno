//! `src/lib/saved-search.ts`; unit `shared:lib#48`, note `shared-lib-48.md`.
//!
//! The server's four: `normalizeParams`, `savedSearchOffered`, `toUrlParams` and `describeParams` in English (the server
//! never passes another language). `paramsFromUrl` and the translated labels are the browser's and stay in TypeScript.
//!
//! The stored JSON is compared as text (one saved search per person and filter set), so [`SavedSearchParams::to_json`]
//! writes what `JSON.stringify(normalizeParams(body))` writes, byte for byte.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::district_query::infer_district_from_query;
use eno_base::multi_facet::{canonical_facet_value, is_multi_facet_key};
use eno_base::rental_homes::{HOMES_ONLY_PARAM_KEY, HOMES_ONLY_PARAM_VALUE, homes_only_view};
use eno_base::taxonomy::{CATEGORY_BY_SLUG, LISTING_TYPE_LABEL, ListingType, facet_param_name};
use eno_base::teachers_constants::TEACHERS_CATEGORY_SLUG;
use eno_base::video_filter::VIDEO_FACET_KEY;
use eno_base::vnd::{MoneyLocale, group_vnd};
use js_compat::{json, number, text, url::Query, value};
use serde::Deserialize;
use serde_json::{Map, Value};

/// The subset of the explorer's filters that is kept and matched on, `SavedSearch.params`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedSearchParams {
    pub category: Option<String>,
    pub subcategory: Option<String>,
    /// Rentals, homes only; `Some(true)` or nothing.
    pub homes_only: Option<bool>,
    pub brand: Option<String>,
    pub model: Option<String>,
    pub listing_type: Option<String>,
    pub q: Option<String>,
    pub district: Option<String>,
    pub condition: Option<String>,
    pub price_min: Option<f64>,
    pub price_max: Option<f64>,
    /// In JavaScript's key order; empty is absent.
    pub attrs: Vec<(String, String)>,
}

impl SavedSearchParams {
    /// `JSON.stringify(p)`: the fields in the order of `normalizeParams`, an absent one left out.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = Map::new();
        let mut put = |name: &str, value: Option<Value>| {
            if let Some(value) = value {
                out.insert(name.to_owned(), value);
            }
        };
        let words = |v: &Option<String>| v.clone().map(Value::from);
        put("category", words(&self.category));
        put("subcategory", words(&self.subcategory));
        put("homesOnly", self.homes_only.map(Value::from));
        put("brand", words(&self.brand));
        put("model", words(&self.model));
        put("listingType", words(&self.listing_type));
        put("q", words(&self.q));
        put("district", words(&self.district));
        put("condition", words(&self.condition));
        put("priceMin", self.price_min.map(Value::from));
        put("priceMax", self.price_max.map(Value::from));
        if !self.attrs.is_empty() {
            let attrs: Map<String, Value> = self
                .attrs
                .iter()
                .map(|(k, v)| (k.clone(), Value::from(v.as_str())))
                .collect();
            put("attrs", Some(Value::Object(attrs)));
        }
        // A map of texts and finite numbers always serialises.
        json::stringify(&Value::Object(out)).unwrap_or_default()
    }

    /// `JSON.parse(stored)`, not normalised, as far as `toUrlParams` reads it: a value of the wrong type counts as it
    /// does there. `None`: the text `null`.
    ///
    /// # Errors
    /// The text is not JSON.
    pub fn from_stored(s: &str) -> Result<Option<Self>, serde_json::Error> {
        let stored = json::parse(s)?;
        if stored.is_null() {
            return Ok(None);
        }
        let truthy = |name: &str| {
            let field = stored.get(name);
            value::truthy(field).then(|| value::to_text(field))
        };
        let amount = |name: &str| stored.get(name).and_then(Value::as_f64);
        let text_of = |(k, v): (String, &Value)| (k, value::to_text(Some(v)));
        let attrs = match stored.get("attrs") {
            Some(Value::Object(map)) => map.iter().map(|(k, v)| text_of((k.clone(), v))).collect(),
            Some(Value::Array(items)) => items
                .iter()
                .enumerate()
                .map(|(i, v)| text_of((i.to_string(), v)))
                .collect(),
            // `Object.entries` of a text: its UTF-16 units.
            Some(Value::String(s)) => s
                .encode_utf16()
                .enumerate()
                .map(|(i, unit)| (i.to_string(), String::from_utf16_lossy(&[unit])))
                .collect(),
            _ => Vec::new(),
        };
        Ok(Some(Self {
            category: truthy("category"),
            subcategory: truthy("subcategory"),
            homes_only: value::truthy(stored.get("homesOnly")).then_some(true),
            brand: truthy("brand"),
            model: truthy("model"),
            listing_type: truthy("listingType"),
            q: truthy("q"),
            district: truthy("district"),
            condition: truthy("condition"),
            price_min: amount("priceMin"),
            price_max: amount("priceMax"),
            attrs,
        }))
    }
}

/// `normalizeParams`: whatever a client sent, as parameters. Anything but an object names nothing.
#[must_use]
pub fn normalize_params(input: &Value) -> SavedSearchParams {
    let kept = |name: &str| {
        input
            .get(name)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && *s != "all")
            .map(|s| text::utf16_truncate(s, 80))
    };
    let amount =
        |name: &str| Some(value::to_number(input.get(name))).filter(|n| n.is_finite() && *n >= 0.0);
    let mut attrs = Map::new();
    if let Some(Value::Object(sent)) = input.get("attrs") {
        for (k, v) in sent {
            let Some(v) = v.as_str().filter(|v| !v.is_empty() && *v != "all") else {
                continue;
            };
            let named = !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            // `attrs["__proto__"] = text` stores nothing in JavaScript.
            if !named || k == "__proto__" {
                continue;
            }
            // A list is not cut at 40: it is rebuilt from the taxonomy, so its length is bounded by the facet's options.
            let v = if is_multi_facet_key(k) || k == VIDEO_FACET_KEY {
                canonical_facet_value(k, v).filter(|list| !list.is_empty())
            } else {
                Some(text::utf16_truncate(v, 40))
            };
            if let Some(v) = v {
                attrs.insert(k.clone(), Value::from(v));
            }
        }
    }
    // Whole-number keys come first, ascending.
    let attrs = match json::as_javascript(Value::Object(attrs)) {
        Value::Object(map) => map
            .into_iter()
            .map(|(k, v)| (k, value::to_text(Some(&v))))
            .collect(),
        _ => Vec::new(),
    };
    let category = kept("category");
    let subcategory = kept("subcategory");
    let homes_only = (input.get("homesOnly") == Some(&Value::Bool(true))
        && homes_only_view(
            category.as_deref(),
            subcategory.as_deref(),
            Some(HOMES_ONLY_PARAM_VALUE),
        ))
    .then_some(true);
    SavedSearchParams {
        homes_only,
        brand: kept("brand"),
        model: kept("model"),
        listing_type: kept("listingType"),
        q: input
            .get("q")
            .and_then(Value::as_str)
            .map(|q| text::utf16_truncate(text::trim(q), 120))
            .filter(|q| !q.is_empty()),
        district: kept("district"),
        condition: input
            .get("condition")
            .and_then(Value::as_str)
            .filter(|c| matches!(*c, "new" | "used"))
            .map(str::to_owned),
        price_min: amount("priceMin"),
        price_max: amount("priceMax"),
        attrs,
        category,
        subcategory,
    }
}

/// `savedSearchOffered`: no saved search on the teachers category (no alert is ever sent about a person).
#[must_use]
pub fn saved_search_offered(category: Option<&str>) -> bool {
    category != Some(TEACHERS_CATEGORY_SLUG)
}

/// `toUrlParams`: the explorer's query that re-applies a saved search. The alert counts what this string filters.
#[must_use]
pub fn to_url_params(p: &SavedSearchParams) -> String {
    let mut query = Query::default();
    let mut set = |name: &str, value: &Option<String>| {
        if let Some(value) = value.as_deref().filter(|v| !v.is_empty()) {
            query.set(name, value);
        }
    };
    set("category", &p.category);
    set("subcategory", &p.subcategory);
    let homes = p.homes_only.filter(|on| *on);
    set(
        HOMES_ONLY_PARAM_KEY,
        &homes.map(|_| HOMES_ONLY_PARAM_VALUE.to_owned()),
    );
    set("brand", &p.brand);
    set("model", &p.model);
    set("type", &p.listing_type);
    set("q", &p.q);
    set("district", &p.district);
    set("condition", &p.condition);
    set("priceMin", &p.price_min.map(number::to_string));
    set("priceMax", &p.price_max.map(number::to_string));
    for (k, v) in &p.attrs {
        let name = facet_param_name(k, p.category.as_deref(), p.subcategory.as_deref());
        // An attribute is sent even when empty.
        query.set(&name, v);
    }
    query.to_string()
}

/// An entry of `DISTRICTS` (components/marketplace/listings-explorer.constants.ts).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct District {
    slug: String,
    name_en: String,
}

/// A test holds that the file reads.
static DISTRICTS: LazyLock<Vec<District>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/listings-districts.json"))
        .unwrap_or_default()
});

/// `.replace(/-/g, ' ').replace(/\b\w/g, upper)`: `\w` is ASCII here, so a letter after `ü` starts a word.
fn title_words(slug: &str) -> String {
    let mut inside = false;
    slug.chars()
        .map(|c| {
            let c = if c == '-' { ' ' } else { c };
            let word = c.is_ascii_alphanumeric() || c == '_';
            let start = word && !inside;
            inside = word;
            if start { c.to_ascii_uppercase() } else { c }
        })
        .collect()
}

/// The district a filter names: the curated one its words read as, else the words themselves.
fn district_label(filter: &str) -> String {
    let find = |slug: &str| DISTRICTS.iter().find(|d| d.slug == slug);
    let curated = find(filter).or_else(|| {
        infer_district_from_query(Some(&filter.replace('-', " "))).and_then(|i| find(i.slug))
    });
    curated.map_or_else(|| title_words(filter), |d| d.name_en.clone())
}

/// `describeParams(p)` in English: the label stored when the client sends none.
///
/// Unlike TypeScript, a category or listing type that is only the name of something every JavaScript object has
/// (`constructor`, `toString`) is an unknown one (decision 27).
#[must_use]
pub fn describe_params(p: &SavedSearchParams) -> String {
    fn given(v: &Option<String>) -> Option<&str> {
        v.as_deref().filter(|v| !v.is_empty())
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(q) = given(&p.q) {
        parts.push(format!("\"{q}\""));
    }
    let (brand, model) = (given(&p.brand), given(&p.model));
    if brand.is_some() || model.is_some() {
        let brand = brand.map(title_words);
        let lead: Vec<&str> = brand.as_deref().into_iter().chain(model).collect();
        parts.push(lead.join(" "));
    } else if let Some(c) = given(&p.category).and_then(|c| CATEGORY_BY_SLUG.get(c)) {
        let homes = p.homes_only == Some(true);
        parts.push(if homes {
            "Homes".to_owned()
        } else {
            c.name.clone()
        });
    }
    if let Some(t) = given(&p.listing_type) {
        let known = serde_json::from_value::<ListingType>(Value::from(t))
            .ok()
            .and_then(|t| LISTING_TYPE_LABEL.get(&t));
        parts.push(known.map_or_else(|| t.to_owned(), |words| words.en.clone()));
    }
    if let Some(district) = given(&p.district) {
        parts.push(district_label(district));
    }
    if p.price_min.is_some() || p.price_max.is_some() {
        let amount = |n: Option<f64>, none: &str| {
            n.filter(|n| *n != 0.0 && !n.is_nan()).map_or_else(
                || none.to_owned(),
                |n| group_vnd(&number::to_string(n), &MoneyLocale::En),
            )
        };
        let lo = amount(p.price_min, "0");
        let hi = amount(p.price_max, "∞");
        parts.push(format!("{lo}–{hi} VND"));
    }
    if parts.is_empty() {
        "All listings".to_owned()
    } else {
        parts.join(" · ")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // a test that cannot read its recording fails
mod tests {
    use super::*;

    /// Half an emoji, which TypeScript keeps where a cut leaves it, reads as U+FFFD (decision 24).
    fn lines(text: &str) -> impl Iterator<Item = Value> {
        text.lines().map(|line| json::parse(line).unwrap())
    }

    const PARAMS: &str = include_str!("../tests/fixtures/shared-lib-48-params.jsonl");
    const STORED: &str = include_str!("../tests/fixtures/shared-lib-48-stored.jsonl");

    fn input(case: &Value) -> Value {
        json::parse(case["in"].as_str().unwrap()).unwrap()
    }

    fn assert_links(case: &Value) {
        let p = normalize_params(&input(case));
        let stored = case["json"]
            .as_str()
            .unwrap()
            .replace("\\ud83d", "\u{fffd}");
        assert_eq!(p.to_json(), stored, "{case}");
        assert_eq!(to_url_params(&p), case["url"].as_str().unwrap(), "{case}");
        // What is stored reads back to the same link.
        let back = SavedSearchParams::from_stored(&p.to_json())
            .unwrap()
            .unwrap();
        assert_eq!(to_url_params(&back), to_url_params(&p), "{case}");
    }

    #[test]
    fn normalizes_and_links_without_attributes_as_typescript() {
        let mut n = 0;
        for case in lines(PARAMS).filter(|case| !input(case)["attrs"].is_object()) {
            assert_links(&case);
            n += 1;
        }
        assert!(n > 80, "{n}");
    }

    #[test]
    fn normalizes_and_links_as_typescript() {
        let mut n = 0;
        for case in lines(PARAMS) {
            assert_links(&case);
            n += 1;
        }
        assert!(n > 150, "{n}");
    }

    #[test]
    fn stored_text_links_as_typescript() {
        let mut n = 0;
        for case in lines(STORED) {
            let stored = case["in"].as_str().unwrap();
            let got = SavedSearchParams::from_stored(stored);
            match case["url"].as_str() {
                Some(url) => assert_eq!(to_url_params(&got.unwrap().unwrap()), url, "{case}"),
                None if case["null"] == true => assert_eq!(got.unwrap(), None, "{case}"),
                None => assert!(got.is_err(), "{case}"),
            }
            n += 1;
        }
        assert!(n > 20, "{n}");
    }

    /// A name every JavaScript object has is an unknown one here (decision 27).
    fn prototype_named(input: &Value) -> bool {
        ["category", "listingType"]
            .iter()
            .any(|k| input[*k] == "constructor")
    }

    #[test]
    fn describes_as_typescript() {
        for case in lines(PARAMS).filter(|case| !prototype_named(&input(case))) {
            let p = normalize_params(&input(&case));
            assert_eq!(
                describe_params(&p),
                case["label"].as_str().unwrap(),
                "{case}"
            );
        }
    }

    #[test]
    fn labels_that_need_no_other_unit() {
        let mut n = 0;
        for case in lines(PARAMS) {
            let input = input(&case);
            let elsewhere = ["priceMin", "priceMax", "attrs"];
            let district = input["district"].as_str();
            if prototype_named(&input)
                || elsewhere.iter().any(|k| input.get(k).is_some())
                || district.is_some_and(|d| d != "all" && DISTRICTS.iter().all(|x| x.slug != d))
            {
                continue;
            }
            let p = normalize_params(&input);
            assert_eq!(
                describe_params(&p),
                case["label"].as_str().unwrap(),
                "{case}"
            );
            n += 1;
        }
        assert!(n > 40, "{n}");
    }

    #[test]
    fn the_districts_read_and_teachers_get_no_alert() {
        assert!(DISTRICTS.len() > 20);
        assert!(!saved_search_offered(Some("teachers")));
        assert!(saved_search_offered(Some("rentals")) && saved_search_offered(None));
    }
}
