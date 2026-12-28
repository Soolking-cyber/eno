#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};

use super::*;

#[test]
fn every_pattern_compiles() {
    for p in [
        &LETTER,
        &NOT_THE_DEVICE_PHRASE,
        &ACCESSORY_AFTER,
        &COMES_WITH,
        &PRICE_WORDS,
        &SPEC,
        &SCREEN_SIZE,
    ] {
        assert!(p.is_some());
    }
}

fn cases(text: &'static str) -> Vec<Value> {
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn queries_as_the_typescript() {
    let all = cases(include_str!(
        "../tests/fixtures/area-listings-4-queries.jsonl"
    ));
    assert!(all.len() > 300);
    for case in all {
        let raw = case["raw"].as_str().unwrap();
        let (words, droppable) = droppable_words(raw);
        assert_eq!(
            json!({"words": words, "droppable": droppable}),
            case["drop"],
            "{raw:?}"
        );
        let model = model_query(raw).map(|m| json!({"q": m.q, "device": m.device}));
        assert_eq!(model.unwrap_or(Value::Null), case["model"], "{raw:?}");
    }
}

#[test]
fn candidates_as_the_typescript() {
    let all = cases(include_str!(
        "../tests/fixtures/area-listings-4-candidates.jsonl"
    ));
    assert!(all.len() > 100);
    for case in all {
        let words: Vec<String> = serde_json::from_value(case["words"].clone()).unwrap();
        let droppable: Vec<bool> = serde_json::from_value(case["droppable"].clone()).unwrap();
        let counts: Vec<i64> = serde_json::from_value(case["counts"].clone()).unwrap();
        assert_eq!(
            json!(word_drop_candidates(&words, &droppable, &counts)),
            case["out"],
            "{case}"
        );
    }
}

#[test]
fn devices_as_the_typescript() {
    let all = cases(include_str!(
        "../tests/fixtures/area-listings-4-devices.jsonl"
    ));
    assert!(all.len() > 200);
    for case in all {
        let listing = case["l"].as_object().map(|l| {
            (
                l.get("title").and_then(Value::as_str),
                l.get("titleVi").and_then(Value::as_str),
            )
        });
        assert_eq!(
            is_device(case["d"].as_str().unwrap(), listing),
            case["out"],
            "{case}"
        );
    }
}
