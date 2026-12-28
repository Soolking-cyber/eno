//! Expected values from `oracle/gate.ts`: the TypeScript route in front of a stand-in for the sweep. What the sweep itself does is tested
//! beside it.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use serde_json::Value;

use super::*;

const GATE: &str =
    include_str!("../../tests/fixtures/area-cron-listing-tombstone-retention-1-gate.jsonl");
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";

fn lines() -> impl Iterator<Item = Value> {
    GATE.lines().map(|line| serde_json::from_str(line).unwrap())
}

/// A service whose database is not there.
fn cx(secret: Option<&str>, host: Option<&str>) -> Cx {
    let database = "postgresql://postgres@127.0.0.1:9/none";
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let settings = [("CRON_SECRET", secret), (STORAGE_HOST, host)];
    let settings = settings
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value?.to_owned())));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

async fn ask(cx: &Cx, method: Method, query: &str, authorization: Option<&str>) -> (u16, String) {
    let uri = if query.is_empty() {
        PATH.to_owned()
    } else {
        format!("{PATH}?{query}")
    };
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = authorization {
        // HTTP drops the space around a header's value before either server sees it.
        request = request.header(header::AUTHORIZATION, value.trim_matches([' ', '\t']));
    }
    let service = any_service(routes().with_state(cx.clone()));
    let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn only_the_timer_starts_a_run() {
    let (mut refused, mut started) = (0, 0);
    for case in lines() {
        let cx = cx(case["secret"].as_str(), Some("https://sb.eno.vn"));
        let query = case["query"].as_str().unwrap();
        let answer = ask(&cx, Method::GET, query, case["header"].as_str()).await;
        // Where TypeScript ran its stand-in, the sweep fails here: it has no database.
        if case["calls"] == 1 {
            started += 1;
            assert_eq!(
                answer,
                (500, r#"{"error":"internal_error"}"#.to_owned()),
                "{case}"
            );
        } else {
            refused += 1;
            let expected = (
                u16::try_from(case["status"].as_u64().unwrap()).unwrap(),
                case["body"].as_str().unwrap().to_owned(),
            );
            assert_eq!(answer, expected, "{case}");
        }
    }
    assert!(refused > 40 && started > 8, "{refused} {started}");
}

#[test]
fn the_answer_is_the_one_typescript_writes() {
    let mut answered = 0;
    for case in lines().filter(|case| case["calls"] == 1 && case["fail"] == false) {
        let counts: Value = serde_json::from_str(case["result"].as_str().unwrap()).unwrap();
        let count = |name: &str| u32::try_from(counts[name].as_u64().unwrap()).unwrap();
        let result = ListingRetentionResult {
            scrubbed: count("scrubbed"),
            media_purged: count("mediaPurged"),
            held: count("held"),
            remaining: count("remaining"),
            no_audit_row: count("noAuditRow"),
        };
        let (status, body) = answer(result, DbTime::from_millis(0).unwrap());
        let body = serde_json::to_string(&body).unwrap();
        let body = body.replace("1970-01-01T00:00:00.000Z", "NOW");
        assert_eq!(
            (u64::from(status.as_u16()), body.as_str()),
            (
                case["status"].as_u64().unwrap(),
                case["body"].as_str().unwrap()
            )
        );
        answered += 1;
    }
    assert!(answered > 8);
}

#[tokio::test]
async fn other_methods_and_a_missing_setting_start_nothing() {
    let ready = cx(Some("s3cret"), Some("https://sb.eno.vn"));
    for method in [Method::HEAD, Method::POST, Method::DELETE] {
        let (status, _) = ask(&ready, method.clone(), "", Some("Bearer s3cret")).await;
        assert_eq!(status, 405, "{method}");
    }
    let (status, _) = ask(&ready, Method::OPTIONS, "", None).await;
    assert_eq!(status, 204);
    let without = cx(Some("s3cret"), None);
    let answer = ask(&without, Method::GET, "", Some("Bearer s3cret")).await;
    assert_eq!(answer, (500, r#"{"error":"internal_error"}"#.to_owned()));
}
