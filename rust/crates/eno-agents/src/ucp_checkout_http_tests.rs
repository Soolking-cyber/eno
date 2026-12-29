//! Against `oracle/doors.ts`: the TypeScript door on the same rows, with a stand-in operation and platform check.
#![allow(clippy::unwrap_used)]

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use axum::{body::Body, http::Request};
use eno_ads::book::AdError;
use eno_db::sqlx;

use super::*;
use crate::ucp_checkout::Refusal;
use crate::ucp_http::tests::{assert_answer, bytes, rows, sql, throwaway};

/// `run` of the recording: the body says what happens.
async fn stand_in(runs: Arc<AtomicU64>, body: Value, profile: String) -> Outcome {
    let runs = runs.fetch_add(1, Ordering::SeqCst) + 1;
    let refusal = |code, message, path| {
        Err(CheckoutFailure::Refused(Refusal {
            code,
            message,
            path,
        }))
    };
    let found = match body["mode"].as_str() {
        Some("none") => return outcome(Ok(None)),
        Some("refuse") => {
            let path = "$.line_items[0].item.id";
            return outcome(refusal("item_unavailable", "Not this one.", path));
        }
        Some("refuse_all") => return outcome(refusal("invalid_line_items", "No line.", "")),
        Some("boom") => {
            let error = AdError::Other("boom".to_owned());
            return outcome(Err(CheckoutFailure::Internal(error)));
        }
        Some("retry") => {
            json!({ "runs": runs, "messages": [{ "type": "info", "content": "a" }, { "type": "error", "code": "checkout_busy", "severity": "recoverable" }] })
        }
        Some("stuck") => {
            json!({ "runs": runs, "messages": [{ "type": "error", "code": "checkout_locked", "severity": "unrecoverable" }] })
        }
        _ => {
            json!({ "zeta": 1, "runs": runs, "profile": profile, "currency": "VND", "id": "chk_1", "body": body })
        }
    };
    outcome(Ok(found.as_object().cloned()))
}

fn agent(said: &Value) -> AgentCheck {
    let text = |name: &str| said[name].as_str().unwrap().to_owned();
    if said["ok"] == true {
        return AgentCheck::Ok {
            profile: text("profile"),
        };
    }
    let content = text("content");
    if let Some(sec) = said["resetSec"].as_i64() {
        let reset_sec = i32::try_from(sec).unwrap();
        return AgentCheck::RateLimited { content, reset_sec };
    }
    AgentCheck::Refused {
        code: text("code").leak(),
        content,
        status: u16::try_from(said["status"].as_u64().unwrap()).unwrap(),
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_checkout_door_as_typescript() {
    let cx = throwaway();
    let recorded = rows(include_str!("../tests/fixtures/ucp-checkout-door.jsonl"));
    let (common, agents) = (&recorded[0]["common"], &recorded[0]["agents"]);
    let runs = Arc::new(AtomicU64::new(0));
    let mut seen = 0;
    for row in &recorded[1..] {
        if let Some(text) = row["sql"].as_str() {
            sql(&cx, text).await;
            continue;
        }
        if let Some(kept) = row["kv"].as_array() {
            let stored: Value = sqlx::query_scalar(
                r#"SELECT jsonb_agg(jsonb_build_object('key', key, 'value', value, 'ten', round(extract(epoch FROM expires_at - now()) / 600)::int) ORDER BY key COLLATE "C") FROM kv_store WHERE key LIKE 'ucp:idem:%'"#,
            )
            .fetch_one(&cx.db)
            .await
            .unwrap();
            assert!(kept.len() > 30);
            assert_eq!(stored, row["kv"]);
            continue;
        }
        if row["fresh"] != false {
            sql(&cx, "TRUNCATE rl_window").await;
        }
        let path = row["path"].as_str().unwrap();
        let mut request = Request::builder()
            .method(row["method"].as_str().unwrap())
            .uri(path);
        for header in row["headers"].as_array().unwrap() {
            // As it arrives: the spaces around a value are not part of it.
            let value = bytes(&header[1]);
            let value = HeaderValue::from_bytes(value.trim_ascii()).unwrap();
            request = request.header(header[0].as_str().unwrap(), value);
        }
        let request = request.body(Body::from(bytes(&row["body"]))).unwrap();
        let op = match row["op"].as_str().unwrap() {
            "create" => Op::Create,
            "read" => Op::Read,
            "change" => Op::Change,
            _ => Op::Complete,
        };
        let before = runs.load(Ordering::SeqCst);
        // `ucp_checkout`, with the recorded platform check in the place of the real one.
        let door = Door::new(request.headers());
        let platform = agent(&agents[row["agent"].as_str().unwrap()]);
        let own = Arc::clone(&runs);
        let run = move |body, profile| stand_in(own, body, profile);
        let got = match checkout_limited(&cx.db, "off-edge").await {
            Some(limited) => door.limited(&limited, "Too many requests; retry shortly."),
            None => match door.admit(platform) {
                Ok(profile) => admitted(&cx.db, &door, "off-edge", request, op, profile, run).await,
                Err(refused) => refused,
            },
        };
        let about = format!("{path} {row:.400}");
        assert_answer(got, &row["res"], common, &about).await;
        assert_eq!(runs.load(Ordering::SeqCst) - before, row["ran"], "{about}");
        seen += 1;
    }
    assert!(seen > 150);
    sql(&cx, "TRUNCATE rl_window, kv_store").await;
}

#[tokio::test]
async fn options_as_typescript() {
    let recorded = rows(include_str!("../tests/fixtures/ucp-catalog-door.jsonl"));
    let options = checkout_options().await;
    assert_answer(options, &recorded[1]["options"], &Value::Null, "checkout").await;
    let catalog = crate::ucp_http::catalog_options().await;
    let allowed = |response: &Response| response.headers()["access-control-allow-headers"].clone();
    assert_eq!(catalog.status(), 204);
    assert_eq!(catalog.headers().len(), 4);
    let common = &recorded[0]["common"]["access-control-allow-headers"];
    assert_eq!(allowed(&catalog), common.as_str().unwrap());
}
