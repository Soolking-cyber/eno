//! `w/shared-lib-10/oracle/district.ts` recorded the TypeScript, and what Postgres finds with its filters.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::HashMap;

use js_compat::json::stringify;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;
use crate::{district_page_base::page_rows, listing_where::Scalar};

const RECORDED: &str = include_str!("../tests/fixtures/shared-lib-10-match.jsonl");

#[derive(Deserialize)]
struct Rules {
    filters: Vec<(Vec<String>, Value)>,
    /// Of the filter of every district.
    digests: HashMap<String, String>,
    longer: HashMap<String, Vec<String>>,
    widened: Vec<(String, String)>,
    rows: Vec<(String, Value)>,
}

fn rules() -> Rules {
    serde_json::from_str(RECORDED.lines().next().unwrap()).unwrap()
}

fn scalar(value: &Scalar) -> Value {
    match value {
        Scalar::Text(text) => json!(text),
        Scalar::Flag(flag) => json!(flag),
        other => panic!("{other:?}"),
    }
}

/// Prisma's words for a filter, as far as these files use them.
fn prisma(filter: &ListingWhere) -> Value {
    let all = |list: &[ListingWhere]| list.iter().map(prisma).collect::<Vec<_>>();
    let (column, test) = match filter {
        // Prisma's short form of several columns.
        ListingWhere::And(list)
            if list
                .iter()
                .all(|one| matches!(one, ListingWhere::Is(_, Test::Equals(_)))) =>
        {
            let parts = list.iter().map(prisma);
            let parts = parts.filter_map(|one| one.as_object().cloned());
            return parts.flatten().collect::<serde_json::Map<_, _>>().into();
        }
        ListingWhere::And(list) => return json!({ "AND": all(list) }),
        ListingWhere::Or(list) => return json!({ "OR": all(list) }),
        ListingWhere::Not(one) => return json!({ "NOT": prisma(one) }),
        ListingWhere::Is(column, test) => (column, test),
        other => panic!("{other:?}"),
    };
    let column = match column {
        Column::District => "district",
        Column::Location => "location",
        Column::CategoryId => "categoryId",
        Column::Verified => "verified",
        Column::Status => "status",
        Column::SubcategorySlug => "subcategorySlug",
        other => panic!("{other:?}"),
    };
    let test = match test {
        Test::Null => Value::Null,
        Test::Equals(value) => scalar(value),
        Test::NotIn(values) => json!({ "notIn": values.iter().map(scalar).collect::<Vec<_>>() }),
        Test::Contains {
            text,
            any_case: false,
        } => json!({ "contains": text }),
        Test::EndsWith {
            text,
            any_case: false,
        } => json!({ "endsWith": text }),
        other => panic!("{other:?}"),
    };
    json!({ column: test })
}

fn filter_of(spellings: &[String]) -> Value {
    let spellings: Vec<&str> = spellings.iter().map(String::as_str).collect();
    prisma(&match_where(&spellings))
}

#[test]
fn the_filters_are_those_of_the_typescript() {
    let rules = rules();
    assert_eq!(rules.filters.len(), 9);
    for (spellings, filter) in rules.filters {
        assert_eq!(filter_of(&spellings), filter, "{spellings:?}");
    }
    assert_eq!(rules.digests.len(), districts().len());
    for d in districts() {
        let digest = Sha256::digest(stringify(&filter_of(&d.spellings)).unwrap());
        let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(digest, rules.digests[&d.slug], "{}", d.slug);
    }
    for (slug, filter) in rules.rows {
        assert_eq!(prisma(&page_rows("c1", &slug)), filter, "{slug}");
    }
}

#[test]
fn longer_spellings_and_wider_searches_as_in_typescript() {
    let rules = rules();
    assert!(rules.longer.len() > districts().len());
    for (slug, longer) in rules.longer {
        assert_eq!(longer_spellings(&slug), longer, "{slug}");
    }
    let wider = districts()
        .iter()
        .filter_map(|d| Some((d.slug.clone(), search_widened(&d.slug)?.to_owned())));
    assert_eq!(wider.collect::<Vec<_>>(), rules.widened);
    assert_eq!(search_widened("constructor"), None);
}

/// A row's district and location, the districts whose filter finds it in Postgres, and the spellings that match its district.
fn rows(recording: &str) -> usize {
    let mut spellings: Vec<&str> = Vec::new();
    for m in districts().iter().flat_map(|d| &d.spellings) {
        if !spellings.contains(&m.as_str()) {
            spellings.push(m);
        }
    }
    let mut checked = 0;
    for line in recording.lines().skip(1) {
        let (district, location, found, matched): (Option<String>, String, Vec<usize>, Vec<usize>) =
            serde_json::from_str(line).unwrap();
        let district = district.unwrap_or_default();
        let places = districts().iter().enumerate().filter(|(_, d)| {
            d.spellings
                .iter()
                .any(|m| text_matches(&district, m) || text_matches(&location, m))
        });
        let places: Vec<usize> = places.map(|(i, _)| i).collect();
        assert_eq!(places, found, "{line}");
        let matches = spellings.iter().enumerate();
        let matches = matches.filter(|(_, m)| text_matches(&district, m));
        assert_eq!(
            matches.map(|(i, _)| i).collect::<Vec<_>>(),
            matched,
            "{line}"
        );
        checked += 1;
    }
    checked
}

#[test]
fn texts_match_as_in_typescript_and_postgres() {
    assert!(rows(RECORDED) > 400);
}

#[test]
#[ignore = "needs the full recording in SHARED_LIB_10_FULL"]
fn the_full_recording_as_in_typescript() {
    let folder = std::env::var("SHARED_LIB_10_FULL").unwrap();
    assert!(rows(&std::fs::read_to_string(format!("{folder}/match.jsonl")).unwrap()) > 6000);
}
