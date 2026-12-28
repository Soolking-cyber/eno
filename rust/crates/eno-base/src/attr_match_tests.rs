//! `shared-lib-6-*.jsonl` is what `oracle/pure.ts` recorded from the TypeScript.
#![allow(clippy::unwrap_used)]

use super::*;
use serde_json::{Value, json};

/// Each line is `[function, input, answer]`. Runs them all and says how many. `SHARED_LIB_6_FULL=<folder>` takes the unpacked full
/// recordings instead.
pub(crate) fn recorded(file: &str, ours: impl Fn(&str, &Value) -> Value) -> usize {
    let small = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let folder = std::env::var("SHARED_LIB_6_FULL").unwrap_or_else(|_| small.to_owned());
    let text = std::fs::read_to_string(format!("{folder}/{file}")).unwrap();
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let answer = ours(case[0].as_str().unwrap(), &case[1]);
        assert_eq!(answer, case[2], "{} of {}", case[0], case[1]);
    }
    text.lines().count()
}

fn needles(n: &AttrNeedles) -> Value {
    json!([n.attributes, n.tokens, n.units])
}

fn answer(name: &str, given: &Value) -> Value {
    let text = |i: usize| given[i].as_str().unwrap();
    match name {
        "needles" => needles(&attr_needles(text(0), text(1))),
        "where" => match attr_where(text(0), text(1), given[2].as_i64().unwrap()) {
            AttrClause::NoFilter => json!("none"),
            AttrClause::PostedSince(at) => json!({ "since": at.millis() }),
            AttrClause::HasVideo => json!("video"),
            AttrClause::All(all) => all.iter().map(needles).collect(),
        },
        // The answers of one filter for many rows.
        "rows" => {
            let matcher = AttrMatcher::new(text(0), text(1));
            let row = |row: &Value| {
                u8::from(matcher.matches(&AttrRow {
                    attributes: row[0].as_str(),
                    facet_tokens: row[1].as_str(),
                    price_unit: row[2].as_str(),
                    listing_type: row[3].as_str(),
                }))
            };
            given[2].as_array().unwrap().iter().map(row).collect()
        }
        "query" => {
            let params = js_compat::url::parse_query(given.as_str().unwrap());
            let range = |c: &RangeClause| {
                let [gte, lte] = [c.gte, c.lte].map(|n| n.map(number::to_string));
                json!([c.column.as_str(), gte, lte])
            };
            let ranges: Vec<Value> = range_where_from(&params).iter().map(range).collect();
            json!([attr_filters_from(&params), ranges])
        }
        "scope" => json!(view_scope(text(0), given[1].as_str())),
        _ => Value::Null,
    }
}

#[test]
fn answers_as_typescript() {
    let n = recorded("shared-lib-6-attr.jsonl", answer);
    assert!(n >= 300, "{n}");
}

#[test]
fn a_posting_window_is_typescripts() {
    let n = recorded("shared-lib-6-posted.jsonl", answer);
    assert!(n >= 40, "{n}");
}

/// A name that every JavaScript object has is a device without other names (decision 27).
#[test]
fn a_member_of_every_object_is_no_device() {
    let only = attr_needles("compatibleWith", "constructor");
    assert_eq!(only.attributes, [r#""compatibleWith":"constructor""#]);
}
