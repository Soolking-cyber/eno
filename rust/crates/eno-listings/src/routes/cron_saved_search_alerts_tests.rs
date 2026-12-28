#![allow(clippy::unwrap_used)] // a test that cannot read its recording fails

use std::sync::Mutex;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{HeaderValue, StatusCode, header};
use axum::routing::any_service;
use eno_db::sqlx::Row;
use serde_json::{Value, json};

use super::*;
use crate::categories::tests::{cx, no_database};
use crate::saved_search_where::tests::{DATABASE, seeded, service};

const ROUTE: &str = include_str!("../../tests/fixtures/area-cron-saved-search-alerts-1-route.json");

/// From `oracle/dry.ts`; a run that started shows as a 500 there, too.
const DRY: &str = include_str!("../../tests/fixtures/area-cron-saved-search-alerts-1-dry.jsonl");

#[derive(Clone, Default)]
struct Phones(Arc<Mutex<Vec<Value>>>);

impl Push for Phones {
    async fn send(&self, profile: Uuid, input: PushInput) -> Result<u32, DbError> {
        let plain = |text: PushText| match text {
            PushText::Plain(text) => text,
            PushText::Pair { .. } => "a pair".to_owned(),
        };
        self.0.lock().unwrap().push(json!({
            "profileId": profile.to_string(),
            "title": plain(input.title),
            "body": input.body.map(plain),
            "url": input.url,
            "tag": input.tag,
        }));
        // As the recorded run: the push of one person fails.
        if profile.to_string().ends_with("13") {
            return Err(DbError::from(sqlx::Error::PoolClosed));
        }
        Ok(2)
    }
}

const SETTINGS: [(&str, &str); 3] = [
    ("CRON_SECRET", "cron-secret"),
    ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
    ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
];

async fn call(cx: &Cx, push: &Phones, authorization: Option<&str>) -> (u16, String) {
    call_with(cx, push, None, authorization).await
}

async fn call_with(
    cx: &Cx,
    push: &Phones,
    query: Option<&str>,
    authorization: Option<&str>,
) -> (u16, String) {
    let mut headers = HeaderMap::new();
    if let Some(value) = authorization {
        headers.insert(header::AUTHORIZATION, HeaderValue::from_str(value).unwrap());
    }
    let answer = serve(cx.clone(), Kept::default(), push.clone(), query, &headers).await;
    status_and_body(answer).await
}

async fn status_and_body(answer: Response) -> (u16, String) {
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), 4096).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// Through the router, as the server gets it.
async fn ask(
    cx: &Cx,
    method: &str,
    query: Option<&str>,
    authorization: Option<&str>,
) -> (u16, String) {
    let query = query.map_or(String::new(), |query| format!("?{query}"));
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}{query}"));
    if let Some(value) = authorization {
        request = request.header(header::AUTHORIZATION, value);
    }
    let router = any_service(routes().with_state(cx.clone()));
    let request = request.body(Body::empty()).unwrap();
    status_and_body(Handler::call(router, request, ()).await).await
}

fn dry_cases() -> Vec<Value> {
    let lines = DRY.lines().map(|line| serde_json::from_str(line).unwrap());
    lines.collect()
}

fn recorded(answer: &Value) -> (u16, String) {
    let status = u16::try_from(answer[0].as_u64().unwrap()).unwrap();
    (status, answer[1].as_str().unwrap().to_owned())
}

#[tokio::test]
async fn without_the_secret_nothing_is_read() {
    let recording: Value = serde_json::from_str(ROUTE).unwrap();
    let cx = cx(no_database().await, &SETTINGS);
    let push = Phones::default();
    for (i, authorization) in [None, Some("Bearer no")].into_iter().enumerate() {
        let got = call(&cx, &push, authorization).await;
        assert_eq!(got, recorded(&recording["refused"][i]));
    }
}

#[tokio::test]
async fn whoever_asks_for_a_dry_run_is_refused() {
    let cx = cx(no_database().await, &SETTINGS);
    let cases = dry_cases();
    assert_eq!(cases.len(), 35);
    for case in &cases {
        let (status, body) = ask(&cx, "GET", case["query"].as_str(), case["auth"].as_str()).await;
        assert_eq!(
            json!([status, body]),
            json!([case["status"], case["body"]]),
            "{case}"
        );
    }
}

/// A run that starts shows as a 500: there is no database.
#[tokio::test]
async fn only_get_starts_a_run() {
    let cx = cx(no_database().await, &SETTINGS);
    for method in ["HEAD", "POST", "PUT", "PATCH", "DELETE"] {
        let got = ask(&cx, method, None, Some("Bearer cron-secret")).await;
        assert_eq!(got, (405, String::new()), "{method}");
    }
}

#[tokio::test]
async fn a_database_that_is_away_is_an_internal_error() {
    let cx = cx(no_database().await, &SETTINGS);
    let (status, body) = call(&cx, &Phones::default(), Some("Bearer cron-secret")).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR.as_u16());
    assert_eq!(body, r#"{"error":"internal_error"}"#);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn alerts_the_searches_as_typescript() {
    let _turn = DATABASE.lock().await;
    let db = seeded().await;
    let recording: Value = serde_json::from_str(ROUTE).unwrap();
    for insert in recording["searches"].as_array().unwrap() {
        let insert = insert.as_str().unwrap().to_owned();
        sqlx::query(sqlx::AssertSqlSafe(insert))
            .execute(db.one_write())
            .await
            .unwrap();
    }
    let cx = cx(service(), &SETTINGS);
    let push = Phones::default();
    let untouched = r#"SELECT (SELECT count(*) FROM "Notification") = 0
        AND (SELECT max("lastNotifiedAt") FROM "SavedSearch" WHERE id <> 's06') < '2026-12-27'"#;
    for case in dry_cases().iter().filter(|case| case["ran"] == false) {
        let got = call_with(&cx, &push, case["query"].as_str(), case["auth"].as_str()).await;
        assert_eq!(
            json!([got.0, got.1]),
            json!([case["status"], case["body"]]),
            "{case}"
        );
    }
    let untouched: bool = sqlx::query_scalar(untouched).fetch_one(&db).await.unwrap();
    assert!(untouched && push.0.lock().unwrap().is_empty());
    let started = DbTime::now();
    let got = call(&cx, &push, Some("Bearer cron-secret")).await;
    assert_eq!(got, recorded(&recording["answer"]));

    let rows = sqlx::query(
        r#"SELECT "recipientId"::text AS "recipientId", type, title, body, url, read FROM "Notification"
           ORDER BY 1, title, url"#,
    )
    .fetch_all(&db)
    .await
    .unwrap();
    let notes: Vec<Value> = rows
        .iter()
        .map(|row| {
            let text = |name: &str| row.get::<String, _>(name);
            json!({
                "recipientId": text("recipientId"), "type": text("type"), "title": text("title"),
                "body": text("body"), "url": text("url"), "read": row.get::<bool, _>("read"),
            })
        })
        .collect();
    assert_eq!(Value::from(notes), recording["notes"]);

    // The search whose cursor already lies ahead is not one the run moved.
    let moved: Vec<String> = sqlx::query_scalar(
        r#"SELECT id FROM "SavedSearch" WHERE "lastNotifiedAt" >= $1 AND id <> 's06' ORDER BY id"#,
    )
    .bind(started)
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(json!(moved), recording["moved"]);
    let cursors: i64 = sqlx::query_scalar(
        r#"SELECT count(DISTINCT "lastNotifiedAt") FROM "SavedSearch" WHERE id = ANY($1)"#,
    )
    .bind(&moved)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(cursors, 1, "every cursor moves to the run's start");

    let mut sent = push.0.lock().unwrap().clone();
    sent.sort_by_key(|push| push["tag"].as_str().unwrap().to_owned());
    assert_eq!(Value::from(sent), recording["pushes"]);

    // A search deleted while the run is on it leaves no row for the bell.
    let run = Run {
        cx: cx.clone(),
        kept: Kept::default(),
        push,
        start: DbTime::now(),
        memo: RequestMemo::new(),
    };
    let gone = Search {
        id: "gone".to_owned(),
        profile_id: Uuid::parse_str("00000000-0000-4000-8000-000000000002").unwrap(),
        label: String::new(),
        params: "{}".to_owned(),
        last_notified_at: started,
        locale: None,
    };
    let words = || "gone".to_owned();
    assert!(run.record(&gone, words(), words(), words()).await.is_err());
    let left: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM "Notification" WHERE title = 'gone'"#)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(left, 0);

    sqlx::query(r#"DELETE FROM "SavedSearch" WHERE notify"#)
        .execute(db.one_write())
        .await
        .unwrap();
    let got = call(&cx, &run.push, Some("Bearer cron-secret")).await;
    assert_eq!(got, recorded(&recording["empty"]));
}
