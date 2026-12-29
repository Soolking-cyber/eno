//! The recording of `oracle/pure.ts`: who the route lets in, what `dryRun` means, and what it answers for a run.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;

use axum::body::{Body as Sent, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};

use super::*;

const GATE: &str = include_str!("../../tests/fixtures/zalo_invite_route.jsonl");

/// A service whose database is not there.
fn cx(secret: Option<&str>) -> Cx {
    let config = DbConfig::new("postgresql://postgres@127.0.0.1:9/none")
        .unwrap()
        .role_check(RoleCheck::Off);
    let secret = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(secret)),
    }
}

async fn ask(cx: &Cx, method: Method, query: Option<&str>, secret: Option<&str>) -> (u16, String) {
    let uri = query.map_or_else(|| PATH.to_owned(), |query| format!("{PATH}?{query}"));
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = secret {
        // HTTP drops the space around a header's value before either server sees it.
        request = request.header(header::AUTHORIZATION, value.trim_matches([' ', '\t']));
    }
    let service = any_service(routes().with_state(cx.clone()));
    let response = Handler::call(service, request.body(Sent::empty()).unwrap(), ()).await;
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

fn run_of(value: &Value) -> InviteRun {
    let number = |name: &str| value[name].as_i64().unwrap();
    InviteRun {
        dry_run: value["dryRun"].as_bool().unwrap(),
        eligible: number("eligible"),
        chat: number("chat"),
        bell: number("bell"),
        paused: number("paused"),
        held: number("held"),
        failed: number("failed"),
        live: value["live"].as_bool(),
        stopped: value["stopped"].as_str().map(|stopped| match stopped {
            "quiet" => Stopped::Quiet,
            "busy" => Stopped::Busy,
            "no-operator" => Stopped::NoOperator,
            "lock-error" => Stopped::LockError,
            "stops-failed" => Stopped::StopsFailed,
            other => panic!("{other}"),
        }),
        left: value["left"].as_i64(),
    }
}

#[tokio::test]
async fn answers_as_typescript_does() {
    let (mut refused, mut answered) = (0, 0);
    for line in GATE.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let cx = cx(case["secret"].as_str());
        let (query, header) = (case["query"].as_str(), case["header"].as_str());
        let status = u16::try_from(case["status"].as_u64().unwrap()).unwrap();
        let body = case["body"].as_str().unwrap();
        let got = ask(&cx, Method::GET, query, header).await;
        let Some(dry) = case["calls"][0].as_bool() else {
            assert_eq!((got.0, got.1.as_str()), (status, body), "{case}");
            refused += 1;
            continue;
        };
        // Where TypeScript began to run, there is no database here.
        assert_eq!(
            got,
            (500, r#"{"error":"internal_error"}"#.to_owned()),
            "{case}"
        );
        assert_eq!(read_dry_run(query.unwrap_or_default()), Some(dry), "{case}");
        if case["run"] != "throw" {
            let (code, sent) = answer(run_of(&case["run"]));
            let sent = to_bytes(Json(sent).into_response().into_body(), 10_000)
                .await
                .unwrap();
            assert_eq!(code.as_u16(), status, "{case}");
            assert_eq!(sent, body, "{case}");
        }
        answered += 1;
    }
    assert_eq!(refused + answered, 84);
}

#[tokio::test]
async fn only_get_starts_a_run() {
    let cx = cx(Some("word"));
    for method in [Method::HEAD, Method::POST, Method::PUT, Method::DELETE] {
        let (status, _) = ask(&cx, method.clone(), None, Some("Bearer word")).await;
        assert_eq!(status, 405, "{method}");
    }
    let (status, _) = ask(&cx, Method::OPTIONS, None, None).await;
    assert_eq!(status, 204);
}
