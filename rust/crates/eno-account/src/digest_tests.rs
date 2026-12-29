//! Expected values from `oracle/pure.ts`: the TypeScript functions over many inputs. `DIGEST_FULL=<folder>` takes the unpacked full
//! recordings. What the database gives is compared in `routes/cron_digest_daily_tests.rs`.
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;

fn recording(name: &str, kept: &str) -> Vec<Value> {
    let text = std::env::var("DIGEST_FULL").map_or_else(
        |_| kept.to_owned(),
        |folder| std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap(),
    );
    text.lines()
        .map(|line| json::parse(line).unwrap())
        .collect()
}

fn owned(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

#[test]
fn headings_homes_and_addresses_as_typescript() {
    let cases = recording(
        "pure",
        include_str!("../tests/fixtures/area-cron-digest-daily-1-pure.jsonl"),
    );
    for case in &cases {
        let a = &case["a"];
        let got = match case["f"].as_str().unwrap() {
            "heading" => json!(home_heading(a.as_str().unwrap())),
            "plausible" => json!(plausible_home(a[0].as_f64(), a[1].as_str())),
            "track" => json!(track(a[0].as_str().unwrap(), a[1].as_str().unwrap()).ok()),
            "thumb" => json!(email_thumb(a.as_str().unwrap())),
            other => panic!("{other}"),
        };
        assert_eq!(got, case["r"], "{case}");
    }
    assert!(cases.len() >= 550, "{}", cases.len());
}

/// The content of a recording: also `getDigestContent`'s answer in the route's.
pub(crate) fn content(value: &Value) -> DigestContent {
    let apartment = |a: &Value| DigestApartment {
        id: owned(&a["id"]).unwrap(),
        heading: owned(&a["heading"]).unwrap(),
        price: a["price"].as_f64().unwrap(),
        currency: owned(&a["currency"]).unwrap(),
        image: owned(&a["image"]).unwrap(),
        area: owned(&a["area"]),
    };
    let teacher = |t: &Value| DigestTeacher {
        id: owned(&t["id"]).unwrap(),
        name: owned(&t["name"]).unwrap(),
        headline: owned(&t["headline"]),
        image: owned(&t["image"]).unwrap(),
    };
    let list = |key: &str| value[key].as_array().unwrap().iter();
    DigestContent {
        apartments: list("apartments").map(apartment).collect(),
        teachers: list("teachers").map(teacher).collect(),
    }
}

#[test]
fn every_byte_of_the_email_as_typescript() {
    let sha = |text: &str| -> String {
        let hash = Sha256::digest(text);
        hash.iter().map(|b| format!("{b:02x}")).collect()
    };
    let cases = recording(
        "render",
        include_str!("../tests/fixtures/area-cron-digest-daily-1-render.jsonl"),
    );
    let mut thrown = 0;
    for case in &cases {
        let text = |key: &str| case[key].as_str().unwrap();
        let mail = render_weekly_digest(
            &content(&case["content"]),
            text("origin"),
            text("unsubscribeUrl"),
            case["recipientName"].as_str(),
            text("siteName"),
        );
        let Ok(mail) = mail else {
            assert_eq!(case["throws"], true, "{case}");
            thrown += 1;
            continue;
        };
        if let Some(whole) = case["whole"].as_array() {
            assert_eq!(json!([mail.text, mail.html]), json!(whole));
        }
        assert_eq!(
            json!([mail.subject, sha(&mail.text), sha(&mail.html)]),
            json!([case["subject"], case["text"], case["html"]]),
            "{case}"
        );
    }
    assert_eq!(thrown, 3);
    assert!(cases.len() >= 60, "{}", cases.len());
}
