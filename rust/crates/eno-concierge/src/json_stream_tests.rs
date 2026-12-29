#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;
use serde_json::{Value, json};

/// Recorded from the TypeScript by `w/area-concierge-5/oracle/json.ts`: `[input, members or "throw", partial text]` a line.
const CASES: &str = include_str!("../tests/fixtures/area-concierge-5-json.jsonl");

#[test]
fn as_the_typescript() {
    let mut checked = 0;
    for line in CASES.lines() {
        let (input, members, partial): (String, Value, String) =
            serde_json::from_str(line).unwrap();
        let got = match top_level_members(&input) {
            Err(_) => json!("throw"),
            Ok(all) => all
                .iter()
                .map(|m| json!([m.key, m.raw, m.complete]))
                .collect(),
        };
        assert_eq!(got, members, "members of {input:?}");
        assert_eq!(partial_text(&input), partial, "partial of {input:?}");
        checked += 1;
    }
    assert!(checked > 500, "{checked}");
}

#[test]
fn a_half_pair() {
    assert_eq!(partial_text(r#""a\ud83d"#), "a");
    assert_eq!(partial_text(r#""a\ud83d\ude00""#), "a\u{1f600}");
    assert_eq!(partial_text(r#""\ude00a""#), "\u{fffd}a");
}
