//! The cases come from `oracle/ingest.ts`, which runs the TypeScript functions.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use serde_json::json;

use super::*;
use crate::job_dms_facts::tests::{recorded, time};

fn answer(raw: &Value, now: DbTime) -> Value {
    match check_post(raw, now) {
        Ok(post) => serde_json::to_value(post).unwrap(),
        Err(rejected) => serde_json::to_value(rejected).unwrap(),
    }
}

#[test]
fn as_the_typescript_checks() {
    let small = include_str!("../tests/fixtures/job_dms_ingest.jsonl");
    let cases = recorded("job_dms_ingest", small);
    let now = time(&cases[0]);
    for case in &cases[1..] {
        if case[0] == "mask" {
            assert_eq!(mask_contacts(case[1].as_str().unwrap()), case[2], "{case}");
        } else {
            assert_eq!(answer(&case[1], now), case[2], "{case}");
        }
    }
    assert!(cases.len() > 200, "{}", cases.len());
}

/// These too were seen in TypeScript; they are long.
#[test]
fn the_limits() {
    let now = time(&json!(1_792_548_000_000_i64));
    let ask = |field: &str, value: String| {
        let mut raw = json!({ "source": "fb", "externalKey": "k", "sourceName": "n", "text": "t" });
        raw[field] = value.into();
        answer(&raw, now)
    };
    let x = |n| "x".repeat(n);
    assert_eq!(ask("text", x(6000))["text"], x(6000));
    assert_eq!(ask("text", x(6001))["reason"], "text_too_long");
    // Masking makes it longer, and the table takes 6,000.
    let masked = ask("text", "a@b.c ".repeat(1000));
    assert_eq!(utf16_len(masked["text"].as_str().unwrap()), 6000);
    assert_eq!(ask("externalKey", x(200))["externalKey"], x(200));
    assert_eq!(
        ask("externalKey", x(201)),
        json!({ "key": x(40), "reason": "externalKey" })
    );
    // A number across the limit is masked whole.
    let title = ask("title", format!("{} 0901 234 567", x(190)));
    assert_eq!(title["title"], format!("{} [phone]", x(190)));
    let url = |n| format!("https://facebook.com/groups/{}/posts/1", x(n));
    assert_eq!(ask("url", url(460))["url"], url(460));
    assert_eq!(ask("url", url(480))["reason"], "url");
}

#[test]
fn a_date_in_words_is_refused() {
    let now = time(&json!(1_792_548_000_000_i64));
    let raw = json!({
        "source": "fb", "externalKey": "k", "sourceName": "n", "text": "t", "postedAt": "20 October 2026 08:00",
    });
    assert_eq!(answer(&raw, now)["reason"], "postedAt");
}
