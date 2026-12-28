//! With the recordings of `w/area-category-rails-1/oracle`: `parse.ts` (what the route asks for) and `e2e.ts` (what it answers on
//! rows).
#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::{Body as Sent, to_bytes},
    http::{Request, StatusCode},
};
use eno_bridge::Bridge;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tower::ServiceExt;

use super::*;

const PARSE: &str = include_str!("../../tests/fixtures/area-category-rails-1-parse.jsonl");
const ROWS: &str = include_str!("../../tests/fixtures/area-category-rails-1-e2e.jsonl");

fn router(database: &str, edition: &str) -> Router {
    let values = [
        ("NEXT_PUBLIC_ENO_EDITION", edition),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
    ];
    let cx = Cx {
        db: Db::open(&DbConfig::new(database).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(eno_core::cx::Config::new(
            values.map(|(name, value)| (name.to_owned(), value.to_owned())),
        )),
    };
    routes().with_state(cx)
}

/// Status, `Content-Type`, `Cache-Control`, body.
async fn ask(
    app: &Router,
    method: &str,
    query: &str,
) -> (StatusCode, Option<String>, Option<String>, String) {
    let request = Request::builder()
        .method(method)
        .uri(format!("{PATH}?{query}"))
        .body(Sent::empty())
        .unwrap();
    let answer = app.clone().oneshot(request).await.unwrap();
    let status = answer.status();
    let read = |name| {
        let value = answer.headers().get(name);
        value.map(|value| value.to_str().unwrap().to_owned())
    };
    let (kind, cache) = (read(header::CONTENT_TYPE), read(header::CACHE_CONTROL));
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (status, kind, cache, body)
}

#[test]
fn the_query_is_read_as_typescript_reads_it() {
    let mut lines = 0;
    for line in PARSE.lines() {
        let (query, lang, deep): (String, Option<String>, bool) =
            serde_json::from_str(line).unwrap();
        let (read, read_deep) = parse(Some(&query));
        assert_eq!(
            (read.map(Language::as_str), read_deep),
            (lang.as_deref(), deep),
            "{query:?}"
        );
        lines += 1;
    }
    assert_eq!(lines, 150);
    assert_eq!(parse(None), (None, false));
}

/// Nothing listens on port 9; and a service of the other edition has no scope.
#[tokio::test]
async fn a_failure_is_internal_error_that_no_cache_is_told_to_keep() {
    for edition in ["marketplace", "services"] {
        let app = router("postgresql://postgres@127.0.0.1:9/none", edition);
        let (status, kind, cache, body) = ask(&app, "GET", "lang=ko").await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(kind.as_deref(), Some(JSON));
        assert_eq!(cache, None);
        assert_eq!(body, r#"{"error":"internal_error"}"#);
    }
}

#[tokio::test]
async fn only_get_is_exported() {
    let app = router("postgresql://postgres@127.0.0.1:9/none", "marketplace");
    assert_eq!(ask(&app, "OPTIONS", "").await.0, StatusCode::NO_CONTENT);
    for method in ["POST", "PUT", "PATCH", "DELETE"] {
        let status = ask(&app, method, "").await.0;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{method}");
    }
}

/// `AREA_CATEGORY_RAILS_1_DB="$(fleetdb area-category-rails-1)"`; its tables are emptied. With `AREA_CATEGORY_RAILS_1` (the folder
/// of `oracle/full/e2e.jsonl`, unpacked) the whole recording is replayed, with every body.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answers_are_those_of_typescript() {
    let url = std::env::var("AREA_CATEGORY_RAILS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let recording = std::env::var("AREA_CATEGORY_RAILS_1").map_or_else(
        |_| ROWS.to_owned(),
        |folder| std::fs::read_to_string(format!("{folder}/e2e.jsonl")).unwrap(),
    );
    let mut lines = recording.lines();
    let seed: String = serde_json::from_str(lines.next().unwrap()).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let app = router(&url, "marketplace");
    let (mut answers, mut texts) = (0, 0);
    for line in lines {
        let line: Value = serde_json::from_str(line).unwrap();
        match line[0].as_str().unwrap() {
            "seed" => {
                let sql = seed
                    .replace("@SEED", &line[1].to_string())
                    .replace("@ROWS", &line[2].to_string())
                    .replace("@CROWD", &line[3].to_string())
                    .replace("@TEACHERS", "'teachers', ");
                let sql = sqlx::raw_sql(AssertSqlSafe(sql));
                sql.execute(&mut admin).await.unwrap();
            }
            "sql" => {
                let sql = sqlx::raw_sql(AssertSqlSafe(line[1].as_str().unwrap().to_owned()));
                sql.execute(&mut admin).await.unwrap();
            }
            _ => {
                let query = line[1].as_str().unwrap();
                let (status, kind, cache, body) = ask(&app, "GET", query).await;
                assert_eq!(u64::from(status.as_u16()), line[2], "{query} {body}");
                assert_eq!(kind.as_deref(), line[3].as_str(), "{query}");
                assert_eq!(cache.as_deref(), line[4].as_str(), "{query}");
                if let Some(expected) = line[6].as_str() {
                    assert_eq!(body, expected, "{query}");
                    texts += 1;
                }
                let hash = Sha256::digest(&body);
                let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
                assert_eq!(hash, line[5], "{query} {body}");
                answers += 1;
            }
        }
    }
    println!("{answers} answers, {texts} compared as text");
    assert_eq!(answers, 58);
}
