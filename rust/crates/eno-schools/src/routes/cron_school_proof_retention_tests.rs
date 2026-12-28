//! The route against the TypeScript route's answers and rows left, on the same seeded rows.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::handler::Handler;
use axum::http::Request;
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck, sqlx};
use eno_fetch::Fetch;
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const SEED: &str = include_str!("../../tests/fixtures/school-proof-retention-seed.sql");
const ROWS: &str = include_str!("../../tests/fixtures/school-proof-retention-rows.sql");
const ANSWERS: &str = include_str!("../../tests/fixtures/school-proof-retention-answers.jsonl");
/// Query, header, status and body, from `oracle/dry.ts`; a run that started shows as a 500 there, too.
const DRY: &str = include_str!("../../tests/fixtures/school-proof-retention-dry.jsonl");
const SECRET: &str = "a-test-secret";

fn router(url: &str, secret: &str) -> Router {
    let config = DbConfig::new(url).unwrap().role_check(RoleCheck::Off);
    let cx = Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([("CRON_SECRET".to_owned(), secret.to_owned())])),
    };
    routes().with_state(cx)
}

/// Status, body with the time of the run replaced, and the `Allow` header.
async fn sent(router: &Router, method: &str, auth: Option<&str>) -> (u16, String, Option<String>) {
    sent_to(router, method, PATH, auth).await
}

async fn sent_to(
    router: &Router,
    method: &str,
    uri: &str,
    auth: Option<&str>,
) -> (u16, String, Option<String>) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(auth) = auth {
        request = request.header("authorization", auth);
    }
    let request = request.body(Body::empty()).unwrap();
    let answer = Handler::call(any_service(router.clone()), request, ()).await;
    let status = answer.status().as_u16();
    let allow = answer.headers().get("allow");
    let allow = allow.map(|allow| allow.to_str().unwrap().to_owned());
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    let mut body = String::from_utf8(body.to_vec()).unwrap();
    if let Some((head, tail)) = body.split_once(r#""checkedAt":""#) {
        let (at, rest) = tail.split_once('"').unwrap();
        assert!(at.len() == 24 && at.ends_with('Z'), "{at}");
        body = format!(r#"{head}"checkedAt":"-"{rest}"#);
    }
    (status, body, allow)
}

fn recorded() -> Vec<Value> {
    ANSWERS
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn dry_cases() -> Vec<Value> {
    let lines = DRY.lines().map(|line| serde_json::from_str(line).unwrap());
    lines.collect()
}

async fn dry_answer(router: &Router, case: &Value) -> Value {
    let query = case["query"].as_str().map(|query| format!("?{query}"));
    let uri = format!("{PATH}{}", query.unwrap_or_default());
    let (status, body, _) = sent_to(router, "GET", &uri, case["auth"].as_str()).await;
    serde_json::json!([status, body])
}

fn answer_of(case: &Value) -> (u16, String) {
    let status = u16::try_from(case[2][0].as_u64().unwrap()).unwrap();
    (status, case[2][1].as_str().unwrap().to_owned())
}

/// Nobody listens at the database's address: a sweep that starts shows as a 500.
#[tokio::test]
async fn who_gets_in_and_by_which_method() {
    const NOWHERE: &str = "postgresql://nobody@127.0.0.1:9/none";
    let ours = router(NOWHERE, SECRET);
    let refused: Vec<Value> = recorded()
        .into_iter()
        .filter(|case| case[0] == "refused")
        .collect();
    assert_eq!(refused.len(), 10);
    for case in &refused {
        let (status, body, _) = sent(&ours, "GET", case[1].as_str()).await;
        assert_eq!((status, body), answer_of(case), "{case}");
    }
    let right = format!("Bearer {SECRET}");
    let (status, body, _) = sent(&ours, "GET", Some(&right)).await;
    assert_eq!(
        (status, body.as_str()),
        (500, r#"{"error":"internal_error"}"#)
    );
    // No secret set: everyone is refused.
    let (status, ..) = sent(&router(NOWHERE, ""), "GET", Some("Bearer ")).await;
    assert_eq!(status, 401);
    for (method, status) in [("HEAD", 405), ("POST", 405), ("PUT", 405), ("DELETE", 405)] {
        assert_eq!(
            sent(&ours, method, Some(&right)).await.0,
            status,
            "{method}"
        );
    }
    let (status, _, allow) = sent(&ours, "OPTIONS", None).await;
    assert_eq!(
        (status, allow.as_deref()),
        (204, Some("GET, HEAD, OPTIONS"))
    );
}

#[tokio::test]
async fn whoever_asks_for_a_dry_run_is_refused() {
    let nowhere = router("postgresql://nobody@127.0.0.1:9/none", SECRET);
    let cases = dry_cases();
    assert_eq!(cases.len(), 35);
    for case in &cases {
        let expected = serde_json::json!([case["status"], case["body"]]);
        assert_eq!(dry_answer(&nowhere, case).await, expected, "{case}");
    }
}

async fn run(admin: &mut PgConnection, sql: &str) {
    sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
        .execute(admin)
        .await
        .unwrap();
}

async fn left(admin: &mut PgConnection) -> Value {
    let lines: Vec<String> = sqlx::query_scalar(ROWS).fetch_all(admin).await.unwrap();
    lines
        .iter()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn sweeps_as_typescript() {
    let url = std::env::var("ENO_SCHOOLS_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let router = router(&url, SECRET);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    run(
        &mut admin,
        "DROP FUNCTION IF EXISTS retention_fails() CASCADE",
    )
    .await;
    run(&mut admin, SEED).await;
    let untouched = left(&mut admin).await;
    for case in dry_cases().iter().filter(|case| case["ran"] == false) {
        let expected = serde_json::json!([case["status"], case["body"]]);
        assert_eq!(dry_answer(&router, case).await, expected, "{case}");
        assert_eq!(left(&mut admin).await, untouched, "{case}");
    }
    for case in recorded() {
        if case[0] == "refused" {
            let (status, body, _) = sent(&router, "GET", case[1].as_str()).await;
            assert_eq!((status, body), answer_of(&case), "{case}");
            assert_eq!(left(&mut admin).await, untouched);
            continue;
        }
        if case[0] == "fails" {
            run(&mut admin, SEED).await;
            run(
                &mut admin,
                r#"CREATE FUNCTION retention_fails() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'no'; END $$;
CREATE TRIGGER retention_fails BEFORE DELETE ON "SchoolVoteEvent" FOR EACH ROW EXECUTE FUNCTION retention_fails()"#,
            )
            .await;
        }
        let (status, body, _) = sent(&router, "GET", case[1].as_str()).await;
        assert_eq!((status, body), answer_of(&case), "{}", case[0]);
        assert_eq!(left(&mut admin).await, case[3], "{}", case[0]);
    }
    run(&mut admin, "DROP FUNCTION retention_fails() CASCADE").await;
}
