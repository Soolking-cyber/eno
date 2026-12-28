//! `src/lib/explorer-url.ts`; unit `shared:lib#15`, note `shared-lib-15.md`.
//!
//! What the address of the listings page says, and its filters written back. ⛔ The browser has its own reader, the TypeScript: both must
//! give one answer, or a page is drawn twice.
//!
//! The scripts that run before the first paint, the rules behind them and the recent searches belong to the page and stay there.
#![warn(unused, clippy::all, clippy::todo)]

use indexmap::IndexMap;
use js_compat::{text::trim, url::Query};
use serde::Serialize;

use crate::district_query::{infer_district_from_query, stripped_under_explicit_district};
use crate::multi_facet::canonical_facet_value;
use crate::rental_homes::homes_only_view;
use crate::taxonomy::{
    facet_param_name, facets_for, migrate_legacy_category_params, range_facets_for,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExplorerSort {
    /// The usual mix, not the newest first: that is `Recent`.
    Newest,
    Recent,
    PriceLow,
    PriceHigh,
    Popular,
}

impl ExplorerSort {
    /// As `sort=` has it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Newest => "newest",
            Self::Recent => "recent",
            Self::PriceLow => "price-low",
            Self::PriceHigh => "price-high",
            Self::Popular => "popular",
        }
    }

    fn read(sort: Option<&str>) -> Self {
        [Self::Recent, Self::PriceLow, Self::PriceHigh, Self::Popular]
            .into_iter()
            .find(|s| Some(s.as_str()) == sort)
            .unwrap_or(Self::Newest)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExplorerView {
    Compact,
    Grid,
    Map,
    Video,
}

impl ExplorerView {
    /// As `view=` has it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Grid => "grid",
            Self::Map => "map",
            Self::Video => "video",
        }
    }

    fn read(view: Option<&str>) -> Option<Self> {
        [Self::Compact, Self::Grid, Self::Map, Self::Video]
            .into_iter()
            .find(|v| Some(v.as_str()) == view)
    }
}

/// `all` stands for no choice; `query`, `line`, `province` and `ward` are empty then.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplorerUrlState {
    pub query: String,
    pub loose_match: bool,
    pub category: String,
    pub district: String,
    pub subcategory: String,
    pub brand: String,
    pub model: String,
    pub line: String,
    pub listing_type: String,
    pub condition: String,
    pub good_price: bool,
    /// Rentals of no chosen kind, homes alone.
    pub homes_only: bool,
    pub sort: ExplorerSort,
    /// `min-max` as typed, either side may be empty; every reader cuts it at `-` itself.
    pub price_range: String,
    /// By the facet's key, in the order of the address.
    pub custom_filters: IndexMap<String, String>,
    /// None: the address names no view.
    pub view: Option<ExplorerView>,
    /// Codes of administrative units. A ward counts only beside a province.
    pub province: String,
    pub ward: String,
    /// The address asks for something else than the plain home page. An order alone, a loose match or `homes` do not.
    pub directed: bool,
}

/// `queryForExplicitDistrict` of `explorer-place.ts`: beside a chosen district the server takes a numbered one out of the words, so the
/// search box shows them without it.
fn query_for_explicit_district(typed: &str, district: Option<&str>) -> String {
    if district.is_none_or(|d| d.is_empty() || d == "all") {
        return typed.to_owned();
    }
    infer_district_from_query(Some(typed))
        .filter(stripped_under_explicit_district)
        .map_or_else(|| typed.to_owned(), |inferred| inferred.rest)
}

/// The code of an administrative unit, or nothing.
fn unit_code(code: Option<&str>) -> &str {
    code.filter(|c| (1..=6).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or("")
}

/// `readExplorerUrl`. The first value of a name counts, and an empty one is none.
#[must_use]
pub fn read_explorer_url(query: &Query) -> ExplorerUrlState {
    let given: Vec<(String, String)> = query
        .iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    let params = migrate_legacy_category_params(&given);
    let text = |name: &str| params.get(name).unwrap_or("");
    let choice = |name: &str| match text(name) {
        "" => "all".to_owned(),
        value => value.to_owned(),
    };
    let category = choice("category");
    let subcategory = choice("subcategory");
    let price_range = match (text("priceMin"), text("priceMax")) {
        ("", "") => "all".to_owned(),
        (min, max) => format!("{min}-{max}"),
    };
    let province = unit_code(params.get("province"));
    let ward = match province {
        "" => "",
        _ => unit_code(params.get("ward")),
    };
    let mut state = ExplorerUrlState {
        query: query_for_explicit_district(text("q"), params.get("district")),
        loose_match: text("match") == "any",
        district: choice("district"),
        brand: choice("brand"),
        model: choice("model"),
        line: text("line").to_owned(),
        listing_type: choice("type"),
        condition: choice("condition"),
        good_price: text("deal") == "good",
        homes_only: homes_only_view(Some(&category), Some(&subcategory), params.get("homes")),
        sort: ExplorerSort::read(params.get("sort")),
        price_range,
        custom_filters: parse_filter_params(&params, &category, &subcategory),
        view: ExplorerView::read(params.get("view")),
        province: province.to_owned(),
        ward: ward.to_owned(),
        category,
        subcategory,
        directed: false,
    };
    state.directed = !has_no_filter(&state) || !state.line.is_empty() || state.view.is_some();
    state
}

/// No words and nothing chosen. Three things are not looked at: the order, the view, and a line, which counts only under a brand.
fn has_no_filter(s: &ExplorerUrlState) -> bool {
    let choices = [
        &s.category,
        &s.subcategory,
        &s.brand,
        &s.model,
        &s.district,
        &s.condition,
        &s.price_range,
        &s.listing_type,
    ];
    choices.into_iter().all(|choice| choice == "all")
        && !s.good_price
        && trim(&s.query).is_empty()
        && s.custom_filters.is_empty()
        && s.province.is_empty()
        && s.ward.is_empty()
}

/// `isSeededFeed`: the first page of the plain home page, in its usual order.
#[must_use]
pub fn is_seeded_feed(s: &ExplorerUrlState) -> bool {
    has_no_filter(s) && s.sort == ExplorerSort::Newest
}

/// A chosen subcategory; `all` is none.
fn chosen(subcategory: &str) -> Option<&str> {
    Some(subcategory).filter(|s| *s != "all")
}

/// `parseFilterParams`: the filters by the facet's key. ⛔ Only facets that this view offers, or a filter would show that filters nothing.
#[must_use]
pub fn parse_filter_params(
    query: &Query,
    category: &str,
    subcategory: &str,
) -> IndexMap<String, String> {
    let sub = chosen(subcategory);
    let ranges = range_facets_for(category, sub);
    let facets = facets_for(category, sub);
    let offers = |key: &str| {
        let mut chips = facets.iter().filter(|f| f.kind.as_deref() != Some("range"));
        chips.any(|f| f.key == key)
    };
    let mut filters = IndexMap::new();
    for (name, value) in query.iter() {
        if let Some(key) = name.strip_prefix("attr_") {
            let value = canonical_facet_value(key, value).filter(|v| !v.is_empty());
            if let Some(value) = value.filter(|_| offers(key)) {
                filters.insert(key.to_owned(), value);
            }
        } else if let Some(column) = name.strip_prefix("range_") {
            let on_column = ranges.iter().find(|f| {
                f.range
                    .as_ref()
                    .is_some_and(|r| r.column.as_str() == column)
            });
            if let Some(facet) = on_column {
                filters.insert(facet.key.clone(), value.to_owned());
            }
        }
    }
    filters
}

/// `applyFilterParams`, the other way. A filter that this view does not offer is left out.
pub fn apply_filter_params(
    query: &mut Query,
    filters: &IndexMap<String, String>,
    category: &str,
    subcategory: &str,
) {
    let sub = chosen(subcategory);
    let facets = facets_for(category, sub);
    for (key, value) in filters {
        if value.is_empty() || value == "all" || !facets.iter().any(|f| f.key == *key) {
            continue;
        }
        if let Some(value) = canonical_facet_value(key, value).filter(|v| !v.is_empty()) {
            query.set(&facet_param_name(key, Some(category), sub), &value);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::{Map, Value, from_value, json};

    /// Recorded from the TypeScript by `w/shared-lib-15/oracle/cases.ts`, `[op, args, answer]` a line.
    const CASES: &str = include_str!("../tests/fixtures/shared-lib-15-explorer.jsonl");

    #[derive(Deserialize)]
    struct Apply {
        before: String,
        cat: String,
        sub: String,
        filters: IndexMap<String, String>,
    }

    /// What is not as in the plain address.
    fn brief(state: &ExplorerUrlState, plain: &Map<String, Value>) -> Value {
        let Value::Object(mut fields) = serde_json::to_value(state).unwrap() else {
            panic!("no object");
        };
        assert!(fields.keys().eq(plain.keys()));
        fields.retain(|name, value| plain[name] != *value);
        Value::Object(fields)
    }

    /// Text, so that the order of the filters counts.
    fn same(got: &Value, want: &Value, case: &Value) {
        assert_eq!(got.to_string(), want.to_string(), "{case}");
    }

    fn check(lines: &str) -> usize {
        let mut plain = Map::new();
        let mut checked = 0;
        for line in lines.lines() {
            let (op, args, want): (String, Value, Value) = serde_json::from_str(line).unwrap();
            let got = match op.as_str() {
                "default" => {
                    plain = from_value(want).unwrap();
                    continue;
                }
                "district" => {
                    let found = infer_district_from_query(args.as_str());
                    let part = |name: &str| want[name].as_str();
                    let found = found.as_ref().map(|i| (i.phrase.as_str(), i.rest.as_str()));
                    assert_eq!(found, part("phrase").zip(part("rest")), "{args}");
                    continue;
                }
                "canonical" => {
                    let (key, raw): (String, String) = from_value(args.clone()).unwrap();
                    json!(canonical_facet_value(&key, &raw))
                }
                "homes" => {
                    let (category, sub, value): (String, String, Option<String>) =
                        from_value(args.clone()).unwrap();
                    json!(homes_only_view(
                        Some(&category),
                        Some(&sub),
                        value.as_deref()
                    ))
                }
                "read" => {
                    let state = read_explorer_url(&Query::parse(args.as_str().unwrap()));
                    json!([brief(&state, &plain), is_seeded_feed(&state)])
                }
                "apply" => {
                    let a: Apply = from_value(args.clone()).unwrap();
                    let mut query = Query::parse(&a.before);
                    apply_filter_params(&mut query, &a.filters, &a.cat, &a.sub);
                    json!([
                        query.to_string(),
                        parse_filter_params(&query, &a.cat, &a.sub)
                    ])
                }
                other => panic!("{other}"),
            };
            same(&got, &want, &args);
            checked += 1;
        }
        checked
    }

    #[test]
    fn as_in_typescript() {
        assert!(check(CASES) > 350);
    }

    /// `SHARED_LIB_15_CASES`: `oracle/full/explorer.jsonl.gz`, unpacked.
    #[test]
    #[ignore = "needs the full recording in SHARED_LIB_15_CASES"]
    fn the_full_recording_as_in_typescript() {
        let path = std::env::var("SHARED_LIB_15_CASES").unwrap();
        assert_eq!(check(&std::fs::read_to_string(path).unwrap()), 16_000);
    }

    #[test]
    fn a_state_as_json() {
        let state = read_explorer_url(&Query::parse("sort=price-low&view=map"));
        let json = serde_json::to_value(&state).unwrap();
        assert_eq!(
            (&json["sort"], &json["view"]),
            (&json!("price-low"), &json!("map"))
        );
        for sort in ["recent", "price-low", "price-high", "popular", "newest"] {
            assert_eq!(ExplorerSort::read(Some(sort)).as_str(), sort);
        }
    }
}
