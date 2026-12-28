#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use axum::{
    body::{Body as Sent, to_bytes},
    extract::Request,
    handler::Handler,
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::as_next_sends;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::*;

/// What the TypeScript `GET` answered (`w/area-categories-1/oracle/x.ts`): one case a line, the last with the database away.
fn cases() -> Vec<Value> {
    let text = include_str!("../../tests/fixtures/area-categories-1-cases.jsonl");
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The year the recording was made in, plus one: the newest model year in it.
const RECORDED_MAX_YEAR: i32 = 2027;

/// The newest model year is that of the running process; the recording has its own.
fn as_recorded(body: &str) -> String {
    let max = time::OffsetDateTime::now_utc().year() + 1;
    let tail = r#","step":1,"unit":null,"column":"year"}"#;
    body.replace(
        &format!(r#""max":{max}{tail}"#),
        &format!(r#""max":{RECORDED_MAX_YEAR}{tail}"#),
    )
}

async fn text(response: Response) -> String {
    let body = to_bytes(response.into_body(), 1 << 22).await.unwrap();
    String::from_utf8(body.to_vec()).unwrap()
}

/// Status, the two headers and every byte of the body, by its hash.
async fn check(response: Response, case: &Value) {
    let name = &case["case"];
    assert_eq!(response.status().as_u16(), case["status"], "{name}");
    for header in ["content-type", "cache-control"] {
        let sent = response.headers().get(header);
        let sent = sent.map(|value| value.to_str().unwrap());
        assert_eq!(sent, case["headers"][header].as_str(), "{name} {header}");
    }
    let body = as_recorded(&text(response).await);
    if let Some(recorded) = case["body"].as_str() {
        assert_eq!(body, recorded, "{name}");
    }
    if let Some(recorded) = case["sha256"].as_str() {
        let hash = Sha256::digest(body.as_bytes());
        let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hash, recorded, "{name}");
    }
}

fn rows(list: &Value) -> Vec<Row> {
    serde_json::from_value(list.clone()).unwrap()
}

/// Category by category first, so that a difference names itself.
#[test]
fn each_category_is_written_as_by_typescript() {
    let meta = include_str!("../../tests/fixtures/area-categories-1-meta.jsonl");
    let cases = cases();
    let all = cases.iter().find(|case| case["case"] == "all").unwrap();
    let returned = rows(&all["returned"]);
    assert_eq!(meta.lines().count(), returned.len());
    assert_eq!(returned.len(), TAXONOMY.len() - 1);
    for recorded in meta.lines() {
        let category: Value = serde_json::from_str(recorded).unwrap();
        let slug = category["slug"].as_str().unwrap();
        let row = returned.iter().find(|row| row.0 == slug).unwrap();
        let got = as_recorded(&body(std::slice::from_ref(row)).unwrap());
        assert_eq!(got, format!(r#"{{"categories":[{recorded}]}}"#), "{slug}");
    }
}

#[tokio::test]
async fn the_rows_typescript_read_are_answered_alike() {
    let cases = cases();
    let mut checked = 0;
    for case in cases.iter().filter(|case| case["failed"].is_null()) {
        check(reply(&rows(&case["returned"])), case).await;
        checked += 1;
    }
    assert_eq!(checked, 6);
}

fn cx(url: &str) -> Cx {
    let config = DbConfig::new(url).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::default()),
    }
}

/// Nobody listens at this database's address.
const NO_DATABASE: &str = "postgresql://nobody@127.0.0.1:9/none";

async fn sent(router: Router, method: &str, path: &str) -> Response {
    let request = Request::builder().method(method).uri(path);
    let request = request.body(Sent::empty()).unwrap();
    Handler::call(any_service(router), request, ()).await
}

#[tokio::test]
async fn a_database_that_is_away_and_the_methods_of_next() {
    let cases = cases();
    let failed = cases.iter().find(|case| case["failed"] == true).unwrap();
    let router = as_next_sends(routes()).with_state(cx(NO_DATABASE));
    let answer = sent(router.clone(), "GET", "/api/categories?x=%zz").await;
    assert!(!answer.headers().contains_key(header::CACHE_CONTROL));
    assert_eq!(answer.status().as_u16(), failed["status"]);
    assert_eq!(answer.headers()[header::CONTENT_TYPE], JSON_CONTENT_TYPE);
    assert_eq!(text(answer).await, failed["body"].as_str().unwrap());

    for (method, status) in [
        ("HEAD", 500),
        ("OPTIONS", 204),
        ("POST", 405),
        ("PUT", 405),
        ("PATCH", 405),
        ("DELETE", 405),
    ] {
        let answer = sent(router.clone(), method, "/api/categories").await;
        assert_eq!(answer.status().as_u16(), status, "{method}");
        let allow = answer.headers().get(header::ALLOW);
        let allow = allow.map(|allow| allow.to_str().unwrap());
        assert_eq!(allow, (status == 204).then_some("GET, HEAD, OPTIONS"));
    }
}

/// The whole route over equal rows, the filter and the database's order included.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_the_typescript_route_answers() {
    let url = std::env::var("ENO_CATEGORIES_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/"),
        "a throwaway database only"
    );
    let cx = cx(&url);
    let router = as_next_sends(routes()).with_state(cx.clone());
    let mut checked = 0;
    for case in cases().iter().filter(|case| case["failed"].is_null()) {
        sqlx::query(r#"DELETE FROM "Category""#)
            .execute(cx.db.one_write())
            .await
            .unwrap();
        // (id, slug, name, nameVi)
        let inserted: Vec<(String, String, String, String)> =
            serde_json::from_value(case["rows"].clone()).unwrap();
        for (id, slug, name, name_vi) in inserted {
            sqlx::query(
                r#"INSERT INTO "Category" (id, slug, name, "nameVi", icon, color) VALUES ($1, $2, $3, $4, 'i', 'c')"#,
            )
            .bind(id)
            .bind(slug)
            .bind(name)
            .bind(name_vi)
            .execute(cx.db.one_write())
            .await
            .unwrap();
        }
        check(sent(router.clone(), "GET", "/api/categories").await, case).await;
        checked += 1;
    }
    assert_eq!(checked, 6);
    sqlx::query(r#"DELETE FROM "Category""#)
        .execute(cx.db.one_write())
        .await
        .unwrap();
}
