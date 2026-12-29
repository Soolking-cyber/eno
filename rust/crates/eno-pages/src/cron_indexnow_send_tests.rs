//! The endpoint rule and the POST, against what the TypeScript did (`oracle/send.test.ts`).

use eno_fetch::HangUp;
use serde_json::Value;

use super::*;

#[path = "cron_indexnow_stand_in.rs"]
mod stand_in;
use stand_in::{Answer, Engine, cases, fnv};

const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/cron-indexnow-send.jsonl.gz");

#[test]
fn the_endpoint_of_typescript() {
    let mut seen = 0;
    for case in cases(FIXTURE) {
        if case["t"] != "endpoint" {
            continue;
        }
        let got = index_now_endpoint(case["in"].as_str());
        assert_eq!(got, case["out"].as_str().unwrap(), "{}", case["in"]);
        seen += 1;
    }
    assert!(seen > 60);
}

fn base64(text: &str) -> Vec<u8> {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut bits, mut have, mut out) = (0_u32, 0, Vec::new());
    for c in text.bytes().filter(|c| *c != b'=') {
        let value = alphabet.iter().position(|a| *a == c).unwrap();
        bits = (bits << 6) | u32::try_from(value).unwrap();
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push(u8::try_from((bits >> have) & 0xff).unwrap());
        }
    }
    out
}

/// The result as the TypeScript's object.
fn told(result: &SendResult) -> Value {
    use serde_json::json;
    match result {
        SendResult::Accepted { batches, statuses } => {
            json!({ "outcome": "accepted", "batches": batches, "statuses": statuses })
        }
        SendResult::Deferred {
            batches,
            statuses,
            status,
            detail,
        } => {
            json!({ "outcome": "deferred", "batches": batches, "statuses": statuses, "status": status, "detail": detail })
        }
        SendResult::Rejected {
            batches,
            statuses,
            status,
            detail,
        } => {
            json!({ "outcome": "rejected", "batches": batches, "statuses": statuses, "status": status, "detail": detail })
        }
    }
}

#[tokio::test]
async fn the_posts_of_typescript() {
    let engine = Engine::start();
    let http = Fetch::inside(HangUp::Fails, &[&engine.url]).unwrap();
    let mut seen = 0;
    for case in cases(FIXTURE) {
        if case["t"] != "send" {
            continue;
        }
        let body = base64(case["body"].as_str().unwrap());
        engine.answer(
            case["answers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|status| Answer {
                    status: status.as_u64().map(|s| u16::try_from(s).unwrap()),
                    body: body.clone(),
                })
                .collect(),
        );
        let urls: Vec<String> = (0..case["n"].as_u64().unwrap())
            .map(|i| {
                let ugly = if i % 7 == 0 {
                    "?q=\"é\u{2028}\u{7f}<&"
                } else {
                    ""
                };
                format!("https://eno.vn/l/{i}{ugly}")
            })
            .collect();
        let key = case["key"].as_str().unwrap();
        let got = send_index_now(&http, &engine.url, key, &urls).await;
        let mut want = case["out"].clone();
        // The text of a failed call is the runtime's own (decision 15).
        if want["detail"] == "fetch failed" {
            want["detail"] = "not reached".into();
        }
        assert_eq!(told(&got), want, "n {} {}", case["n"], case["answers"]);
        let posts = engine.posts();
        assert!(
            posts
                .iter()
                .all(|(kind, _)| kind == "application/json; charset=utf-8")
        );
        let sent: Vec<String> = posts.iter().map(|(_, body)| fnv(body)).collect();
        assert_eq!(serde_json::to_value(sent).unwrap(), case["posts"]);
        seen += 1;
    }
    assert!(seen > 80);
}
