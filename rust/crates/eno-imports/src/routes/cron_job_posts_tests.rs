//! Expected values from `oracle/route.ts`: the TypeScript route on a throwaway database with the clock stopped.
//!
//! The ignored ones: `ENO_CRON_JOB_POSTS_DB="$(fleetdb area-cron-job-posts-1)"`, whose job posts are emptied. They share
//! that table, so: `--include-ignored --test-threads=1`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;

use super::*;

const CASES: [&str; 3] = [
    include_str!("../../tests/fixtures/area-cron-job-posts-1-1.jsonl"),
    include_str!("../../tests/fixtures/area-cron-job-posts-1-2.jsonl"),
    include_str!("../../tests/fixtures/area-cron-job-posts-1-3.jsonl"),
];
/// Where the recording stopped the clock: 2026-10-20T12:00:00Z.
const NOW_MS: i64 = 1_792_497_600_000;
const SECRET: &str = "cron-secret";
/// The rows as the recording reads them.
const DUMP: &str = r#"select (to_jsonb(t) - 'id' || case when length(t.text) > 200
    then jsonb_build_object('text', 'len=' || length(t.text) || ' md5=' || md5(t.text)) else '{}'::jsonb end)::text
  from "ExternalJobPost" t order by source collate "C", "externalKey" collate "C""#;
const POST_A: &str = r#"{"posts":[{"source":"fb","externalKey":"123:456","sourceName":"g","text":"We are hiring"}]}"#;
const ACCEPTED_A: &str = r#"{"accepted":["123:456"],"duplicate":[],"rejected":[]}"#;

fn now() -> DbTime {
    DbTime::from_millis(NOW_MS).unwrap()
}

fn database(url: &str) -> Db {
    Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

/// A database that is not there.
fn nowhere() -> Db {
    database("postgresql://nobody@127.0.0.1:9/none")
}

fn url() -> String {
    let url = std::env::var("ENO_CRON_JOB_POSTS_DB").expect("ENO_CRON_JOB_POSTS_DB is not set");
    assert!(
        url.contains("@127.0.0.1:5571/"),
        "not the throwaway database"
    );
    url
}

fn cx(db: Db, secret: Option<&str>) -> Cx {
    let secret = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(secret)),
    }
}

fn request(method: Method, authorization: Option<&str>, body: impl Into<Body>) -> Request {
    let mut request = Request::builder().method(method).uri(PATH);
    if let Some(value) = authorization {
        request = request.header(header::AUTHORIZATION, value);
    }
    request.body(body.into()).unwrap()
}

async fn read(response: Response) -> (u16, String) {
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn ask(cx: &Cx, request: Request) -> Response {
    any_service(routes().with_state(cx.clone()))
        .call(request, ())
        .await
}

/// A request with the right secret, through the router.
async fn post(cx: &Cx, body: impl Into<Body>) -> (u16, String) {
    let bearer = format!("Bearer {SECRET}");
    read(ask(cx, request(Method::POST, Some(&bearer), body)).await).await
}

/// The body with the clock of the recording.
async fn answered(db: &Db, body: impl Into<Body>) -> (u16, String) {
    let request = request(Method::POST, None, body);
    read(answer(db, request, now).await).await
}

fn error(code: &str) -> String {
    format!(r#"{{"error":"{code}"}}"#)
}

#[tokio::test]
async fn only_the_cron_secret_opens_the_door() {
    let open = cx(nowhere(), Some(SECRET));
    for authorization in [
        None,
        Some("Bearer wrong"),
        Some("cron-secret"),
        Some("bearer cron-secret"),
        Some("Bearer cron-secret2"),
        Some("Bearer "),
    ] {
        let response = ask(&open, request(Method::POST, authorization, POST_A)).await;
        assert_eq!(
            read(response).await,
            (401, error("forbidden")),
            "{authorization:?}"
        );
    }
    for secret in [None, Some("")] {
        let shut = cx(nowhere(), secret);
        for authorization in ["Bearer ", "Bearer cron-secret"] {
            let asked = request(Method::POST, Some(authorization), POST_A);
            assert_eq!(read(ask(&shut, asked).await).await.0, 401, "{secret:?}");
        }
    }
}

#[tokio::test]
async fn only_post_is_exported() {
    let cx = cx(nowhere(), Some(SECRET));
    for method in [Method::GET, Method::HEAD, Method::PUT, Method::DELETE] {
        let asked = request(method.clone(), Some("Bearer cron-secret"), Body::empty());
        assert_eq!(ask(&cx, asked).await.status(), 405, "{method}");
    }
    let options = request(Method::OPTIONS, None, Body::empty());
    assert_eq!(ask(&cx, options).await.status(), 204);
}

#[tokio::test]
async fn what_needs_no_database() {
    let cx = cx(nowhere(), Some(SECRET));
    let response = ask(
        &cx,
        request(Method::POST, Some("Bearer cron-secret"), r#"{"posts":[]}"#),
    )
    .await;
    let kind = &response.headers()[header::CONTENT_TYPE];
    assert_eq!(kind, "application/json;charset=utf-8");
    assert_eq!(
        read(response).await,
        (
            200,
            r#"{"accepted":[],"duplicate":[],"rejected":[]}"#.to_owned()
        )
    );
    for body in ["", "x", "null", "[]", "{}", r#"{"posts":{}}"#] {
        assert_eq!(post(&cx, body).await, (400, error("bad_body")), "{body}");
    }
    let many = json!({ "posts": vec![1; 51] }).to_string();
    let too_many = r#"{"error":"too_many_posts","max":50}"#.to_owned();
    assert_eq!(post(&cx, many).await, (413, too_many));
    // The clock of the service, and a database that is not asked.
    let refused =
        r#"{"accepted":[],"duplicate":[],"rejected":[{"key":"(no key)","reason":"source"}]}"#;
    assert_eq!(
        post(&cx, r#"{"posts":[7]}"#).await,
        (200, refused.to_owned())
    );
}

#[tokio::test]
async fn the_cap_is_ten_mebibytes() {
    let cx = cx(nowhere(), Some(SECRET));
    let body = |length: usize| {
        let frame = r#"{"x":"","posts":[]}"#;
        frame.replace(
            r#""x":"""#,
            &format!(r#""x":"{}""#, "a".repeat(length - frame.len())),
        )
    };
    assert_eq!(post(&cx, body(MOST_BYTES)).await.0, 200);
    assert_eq!(
        post(&cx, body(MOST_BYTES + 1)).await,
        (400, error("bad_body"))
    );
}

#[tokio::test]
async fn a_database_that_fails_is_an_internal_error() {
    let cx = cx(nowhere(), Some(SECRET));
    assert_eq!(post(&cx, POST_A).await, (500, error("internal_error")));
}

/// `<<c:n>>` of the recording: n times c.
fn expand(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("<<") {
        let (token, after) = after.split_once(">>").unwrap();
        let (piece, times) = token.rsplit_once(':').unwrap();
        out.push_str(before);
        out.push_str(&piece.repeat(times.parse().unwrap()));
        rest = after;
    }
    out + rest
}

fn bytes_of(case: &Value) -> Vec<u8> {
    match case["bytesHex"].as_str() {
        Some(hex) => (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect(),
        None => expand(case["body"].as_str().unwrap()).into_bytes(),
    }
}

async fn run(connection: &mut PgConnection, statement: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(statement.to_owned()))
        .execute(connection)
        .await
        .unwrap();
}

async fn reset(connection: &mut PgConnection) {
    run(
        connection,
        r#"drop trigger if exists boom on "ExternalJobPost""#,
    )
    .await;
    run(connection, r#"truncate "ExternalJobPost""#).await;
}

async fn rows(connection: &mut PgConnection) -> Vec<Value> {
    let rows: Vec<String> = sqlx::query_scalar(DUMP)
        .fetch_all(connection)
        .await
        .unwrap();
    rows.iter()
        .map(|row| serde_json::from_str(row).unwrap())
        .collect()
}

/// Where the port differs, by the name of the case: status, answer and number of rows.
fn differs(name: &str) -> Option<(u16, String, usize)> {
    let refused = |key: &str, reason: &str| {
        format!(
            r#"{{"accepted":[],"duplicate":[],"rejected":[{{"key":"{key}","reason":"{reason}"}}]}}"#
        )
    };
    match name {
        "differs: number beyond a double" | "differs: more than 128 levels" => {
            Some((400, error("bad_body"), 0))
        }
        "differs: a date in words" => Some((200, refused("123:456", "postedAt"), 0)),
        "differs: half an emoji in a refused key" => {
            Some((200, refused("a\u{fffd}", "externalKey"), 0))
        }
        _ => None,
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let url = url();
    let db = database(&url);
    let mut connection = PgConnection::connect(&url).await.unwrap();
    let mut wrong = Vec::new();
    let mut count = 0;
    for line in CASES.iter().flat_map(|file| file.lines()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let name = case["name"].as_str().unwrap();
        reset(&mut connection).await;
        for statement in case["before"].as_array().unwrap() {
            run(&mut connection, statement.as_str().unwrap()).await;
        }
        let (status, body) = answered(&db, bytes_of(&case)).await;
        let left = rows(&mut connection).await;
        count += 1;
        if let Some(expected) = differs(name) {
            assert_eq!((status, body, left.len()), expected, "{name}");
            continue;
        }
        let theirs = case["rows"].as_array().unwrap();
        if u64::from(status) != case["status"].as_u64().unwrap()
            || body != case["answer"].as_str().unwrap()
            || &left != theirs
        {
            wrong.push(format!("{name}: {status} {body} {left:?}\n  not {line}"));
        }
    }
    reset(&mut connection).await;
    assert!(
        wrong.is_empty(),
        "{} of {count}:\n{}",
        wrong.len(),
        wrong.iter().take(5).cloned().collect::<Vec<_>>().join("\n")
    );
    assert_eq!(count, 141);
}

/// Waits until a statement of the route waits for the lock that the test holds.
async fn blocked(connection: &mut PgConnection) {
    for _ in 0..500 {
        let waiting: i64 = sqlx::query_scalar(
            "select count(*) from pg_stat_activity
              where datname = current_database() and wait_event_type = 'Lock'",
        )
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        if waiting > 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nothing waits");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_parallel_sender_that_was_first_still_leaves_the_key_accepted() {
    let url = url();
    let db = database(&url);
    let mut watch = PgConnection::connect(&url).await.unwrap();
    let mut other = PgConnection::connect(&url).await.unwrap();
    reset(&mut watch).await;
    run(&mut other, "begin").await;
    run(
        &mut other,
        r#"insert into "ExternalJobPost" (id, source, "externalKey", "sourceName", text)
           values ('other', 'fb', '123:456', 'first', 'first')"#,
    )
    .await;
    let asking = tokio::spawn({
        let db = db.clone();
        async move { answered(&db, POST_A).await }
    });
    blocked(&mut watch).await;
    run(&mut other, "commit").await;
    assert_eq!(asking.await.unwrap(), (200, ACCEPTED_A.to_owned()));
    let left = rows(&mut watch).await;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0]["text"], "first");
    reset(&mut watch).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_sender_that_hangs_up_stops_neither_the_insert_nor_the_purge() {
    let url = url();
    let db = database(&url);
    let mut watch = PgConnection::connect(&url).await.unwrap();
    let mut other = PgConnection::connect(&url).await.unwrap();
    reset(&mut watch).await;
    run(
        &mut watch,
        r#"insert into "ExternalJobPost" (id, source, "externalKey", "sourceName", text, "receivedAt")
           values ('old', 'fb', 'old', 'g', 't', '2026-01-01')"#,
    )
    .await;
    run(&mut other, "begin").await;
    // Lets the route read and holds its insert.
    run(
        &mut other,
        r#"lock table "ExternalJobPost" in exclusive mode"#,
    )
    .await;
    let asking = tokio::spawn({
        let db = db.clone();
        async move { answered(&db, POST_A).await }
    });
    blocked(&mut watch).await;
    asking.abort();
    assert!(asking.await.unwrap_err().is_cancelled());
    run(&mut other, "commit").await;
    let mut left = rows(&mut watch).await;
    for _ in 0..500 {
        if left.len() == 1 && left[0]["externalKey"] == "123:456" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
        left = rows(&mut watch).await;
    }
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0]["externalKey"], "123:456");
    let again = r#"{"accepted":[],"duplicate":["123:456"],"rejected":[]}"#;
    assert_eq!(answered(&db, POST_A).await, (200, again.to_owned()));
    reset(&mut watch).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn through_the_router_with_the_clock_of_the_service() {
    let url = url();
    let mut watch = PgConnection::connect(&url).await.unwrap();
    reset(&mut watch).await;
    let cx = cx(database(&url), Some(SECRET));
    let before = DbTime::now();
    assert_eq!(post(&cx, POST_A).await, (200, ACCEPTED_A.to_owned()));
    let (id, received, updated): (String, DbTime, DbTime) =
        sqlx::query_as(r#"select id, "receivedAt", "updatedAt" from "ExternalJobPost""#)
            .fetch_one(&mut watch)
            .await
            .unwrap();
    assert!(id.len() >= 24 && id.starts_with('c'), "{id}");
    assert!(received.millis() >= before.millis() && received == updated);
    reset(&mut watch).await;
}
