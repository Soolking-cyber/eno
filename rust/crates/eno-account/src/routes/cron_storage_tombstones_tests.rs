//! Expected values from `oracle/record.ts`: the TypeScript route with stand-ins for the sweep and the status.
#![allow(clippy::unwrap_used, clippy::panic, clippy::cast_possible_truncation)]

use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use indexmap::IndexMap;
use serde_json::json;

use super::*;
use crate::storage_tombstones_sweep_svc::tests::{Files, NOWHERE, Throwaway, cx, lines};

const GATE: &str = include_str!("../../tests/fixtures/area-cron-storage-tombstones-1-gate.jsonl");
const ANSWERS: &str =
    include_str!("../../tests/fixtures/area-cron-storage-tombstones-1-answers.jsonl");

async fn ask(cx: &Cx, method: Method, query: Option<&str>, auth: Option<&str>) -> (u16, String) {
    let query = query.map_or(String::new(), |query| format!("?{query}"));
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}{query}"));
    if let Some(auth) = auth {
        request = request.header(header::AUTHORIZATION, auth);
    }
    let service = any_service(routes().with_state(cx.clone()));
    let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    body_of(response).await
}

async fn body_of(response: Response) -> (u16, String) {
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// A service whose database is not there.
fn without_database(secret: Option<&str>) -> Cx {
    let database = format!("postgresql://nobody@{}/none", &NOWHERE["http://".len()..]);
    let secret = secret.map(|secret| ("CRON_SECRET", secret));
    cx(&database, None, secret.as_slice())
}

#[tokio::test]
async fn only_the_timer_starts_a_run_and_only_one_word_reads() {
    let (mut refused, mut swept, mut asked) = (0, 0, 0);
    for case in lines(GATE) {
        let cx = without_database(case["secret"].as_str());
        let (query, auth) = (case["query"].as_str(), case["header"].as_str());
        let (status, body) = ask(&cx, Method::GET, query, auth).await;
        let (sweeps, reads) = (case["swept"] == 1, case["asked"] == 1);
        if sweeps || reads {
            // Where TypeScript ran a stand-in, the work fails here: it has no database.
            let expected = (500, r#"{"error":"internal_error"}"#);
            assert_eq!((status, body.as_str()), expected, "{case}");
            // A fragment never reaches a server.
            let query = query.and_then(|query| query.split('#').next());
            assert_eq!(only_reads(&search_params(query)), reads, "{case}");
            swept += usize::from(sweeps);
            asked += usize::from(reads);
        } else {
            assert_eq!(u64::from(status), case["status"], "{case}");
            assert_eq!(body, case["body"].as_str().unwrap(), "{case}");
            refused += 1;
        }
    }
    assert_eq!((refused, swept, asked), (140, 27, 7));
}

#[tokio::test]
async fn only_get_starts_a_run() {
    let cx = without_database(Some("word"));
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        for query in [None, Some("status=1")] {
            let got = ask(&cx, method.clone(), query, Some("Bearer word")).await;
            assert_eq!(got, (status, String::new()), "{method}");
        }
    }
}

#[tokio::test]
async fn the_answers_are_those_of_typescript() {
    let mut cases = 0;
    for case in lines(ANSWERS) {
        let value = &case["value"];
        let count = |name: &str| value[name].as_i64().unwrap();
        let time = |name: &str| {
            let millis = js_compat::date::parse(value[name].as_str()?).ok()?;
            DbTime::from_millis(millis as i64)
        };
        let answer = if value.is_null() {
            unhandled(&DbError::from(eno_db::sqlx::Error::PoolTimedOut)).into_response()
        } else if case["kind"] == "status" {
            let by_reason = value["byReason"].as_object().unwrap().iter();
            let status = TombstoneStatus {
                queued: count("queued"),
                due: count("due"),
                failing: count("failing"),
                oldest_due_at: time("oldestDueAt"),
                oldest_queued_at: time("oldestQueuedAt"),
                by_reason: by_reason
                    .map(|(reason, n)| (reason.clone(), n.as_i64().unwrap()))
                    .collect::<IndexMap<_, _>>(),
                checked_at: time("checkedAt").unwrap(),
            };
            Json(StatusAnswer { ok: true, status }).into_response()
        } else {
            let made = |name: &str| value[name].as_u64().unwrap();
            let sweep = TombstoneSweep {
                removed: made("removed"),
                dropped: made("dropped"),
                failed: made("failed"),
                skipped: made("skipped"),
                remaining: count("remaining"),
                queued: count("queued"),
            };
            let checked_at = DbTime::from_millis(0).unwrap();
            let answer = SweepAnswer {
                ok: true,
                sweep,
                checked_at,
            };
            Json(answer).into_response()
        };
        assert_eq!(
            answer.headers()[header::CONTENT_TYPE],
            case["type"].as_str().unwrap()
        );
        let (status, body) = body_of(answer).await;
        let body = body.replace("1970-01-01T00:00:00.000Z", "NOW");
        assert_eq!(u64::from(status), case["status"], "{case}");
        assert_eq!(body, case["body"].as_str().unwrap(), "{case}");
        cases += 1;
    }
    assert_eq!(cases, 6);
}

const SECRET: &[(&str, &str)] = &[("CRON_SECRET", "word")];
const WORD: Option<&str> = Some("Bearer word");

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn status_reads_head_does_nothing_and_get_sweeps() {
    let mut db = Throwaway::open().await;
    db.queue(&["p/a.pdf", "p/b.pdf"]).await;
    let files = Files::default();
    let cx = cx(&db.url, Some(&files.open().await), SECRET);
    for query in [None, Some("status=1")] {
        assert_eq!(ask(&cx, Method::HEAD, query, WORD).await.0, 405);
    }
    let (status, body) = ask(&cx, Method::GET, Some("status=1"), WORD).await;
    assert!(!body.contains(".pdf"), "{body}");
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!((status, &body["due"]), (200, &json!(2)));
    assert_eq!(body["byReason"], json!({ "account_deleted": 2 }));
    assert_eq!(files.asked().len(), 0);
    let before = DbTime::now().to_string();
    let (status, body) = ask(&cx, Method::GET, None, WORD).await;
    let mut body: Value = serde_json::from_str(&body).unwrap();
    let checked = body.as_object_mut().unwrap().remove("checkedAt").unwrap();
    let checked = checked.as_str().unwrap();
    assert!(*before <= *checked && *checked <= *DbTime::now().to_string());
    let counts = json!({ "ok": true, "removed": 2, "dropped": 0, "failed": 0, "skipped": 0, "remaining": 0, "queued": 0 });
    assert_eq!((status, body), (200, counts));
    assert_eq!(files.asked().len(), 2);
    assert_eq!(db.paths().await, Value::Null);
}

/// The caller hangs up while the storage deletes, and the service is told to stop: the row of the file that is gone goes, too, and the next
/// one stays due.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_row_is_finished_when_the_caller_has_gone() {
    let mut db = Throwaway::open().await;
    db.queue(&["a", "b"]).await;
    let files = Files {
        slow: Duration::from_millis(900),
        ..Files::default()
    };
    let cx = cx(&db.url, Some(&files.open().await), SECRET);
    let request = ask(&cx, Method::GET, None, WORD);
    let gone = tokio::time::timeout(Duration::from_millis(500), request).await;
    assert!(gone.is_err(), "the storage holds the run");
    assert_eq!(files.asked().len(), 1);
    assert_eq!(db.paths().await, json!(["a", "b"]));
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    assert_eq!(db.paths().await, json!(["b"]));
    assert_eq!(files.asked().len(), 1);
}
