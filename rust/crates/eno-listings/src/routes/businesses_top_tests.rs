//! The route on the rows and with the answers of `w/area-businesses-1/oracle/route.ts` (TypeScript's `GET`).
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{Method, Request, StatusCode},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

fn cx(database: &str, settings: &[(&str, &str)]) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let settings = settings
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

async fn ask(route: &MethodRouter<()>, method: Method) -> (StatusCode, Response) {
    let request = Request::builder()
        .method(method)
        .uri("/api/businesses/top?limit=1&lang=vi")
        .body(Body::empty())
        .unwrap();
    let response = Handler::call(route.clone(), request, ()).await;
    (response.status(), response)
}

async fn text(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

const MARKETPLACE: [(&str, &str); 2] = [
    ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
    ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
];

/// Nothing listens on port 1.
fn unreachable() -> MethodRouter<()> {
    methods().with_state(cx("postgresql://nobody@127.0.0.1:1/none", &MARKETPLACE))
}

#[tokio::test]
async fn post_is_not_exported() {
    let (status, response) = ask(&unreachable(), Method::POST).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(text(response).await, "");
}

/// The log goes to the process's own stderr, so the test below runs again in a process of its own.
#[test]
fn a_failed_read_is_logged_with_op_path_and_method() {
    let name = "routes::businesses_top::tests::a_failed_read_is_the_bare_code_for_get_and_head";
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--nocapture"])
        .output()
        .unwrap();
    assert!(child.status.success());
    let log = String::from_utf8(child.stderr).unwrap();
    for method in ["GET", "HEAD"] {
        let line = format!(
            r#"{{"op":"route.unhandled","path":"/api/businesses/top","method":"{method}","severity":"ERROR","#
        );
        assert_eq!(log.matches(&line).count(), 1, "{log}");
    }
}

#[tokio::test]
async fn a_failed_read_is_the_bare_code_for_get_and_head() {
    let route = unreachable();
    for method in [Method::GET, Method::HEAD] {
        let (status, response) = ask(&route, method.clone()).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(response.headers().get(header::CACHE_CONTROL).is_none());
        let body = if method == Method::HEAD {
            ""
        } else {
            r#"{"error":"internal_error"}"#
        };
        assert_eq!(text(response).await, body);
    }
}

/// A line is `[name, rows, status, cache-control, content-type, sha-256 of the body, the body where short]`; in the whole
/// recording the last one is always there.
async fn replay(kept: &str, name: &str, allowed: Option<&str>) {
    let url = std::env::var("AREA_BUSINESSES_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    // The whole recording: `oracle/full/*.gz` of the unit, unpacked in the folder `AREA_BUSINESSES_1_FULL`.
    let text_of = std::env::var("AREA_BUSINESSES_1_FULL").map_or_else(
        |_| kept.to_owned(),
        |folder| std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap(),
    );
    let mut settings = MARKETPLACE.to_vec();
    if let Some(allowed) = allowed {
        settings.push(("MARKETPLACE_ALLOWED_OWNER_EMAILS", allowed));
    }
    let route = methods().with_state(cx(&url, &settings));
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut cases = 0;
    for line in text_of.lines() {
        let line: Value = serde_json::from_str(line).unwrap();
        let rows = line[1].as_str().unwrap().to_owned();
        sqlx::raw_sql(AssertSqlSafe(rows))
            .execute(&mut admin)
            .await
            .unwrap();
        let case = line[0].as_str().unwrap();
        let (status, response) = ask(&route, Method::GET).await;
        assert_eq!(u64::from(status.as_u16()), line[2], "{case}");
        let header = |name| response.headers().get(name).map(|v| v.to_str().unwrap());
        assert_eq!(header(header::CACHE_CONTROL), line[3].as_str(), "{case}");
        assert_eq!(header(header::CONTENT_TYPE), line[4].as_str(), "{case}");
        // Bun sends a HEAD answer as the GET one without its body.
        let (head, empty) = ask(&route, Method::HEAD).await;
        assert_eq!(head, status, "{case}");
        assert_eq!(
            empty
                .headers()
                .get(header::CACHE_CONTROL)
                .map(|v| v.to_str().unwrap()),
            line[3].as_str(),
            "{case}"
        );
        assert_eq!(text(empty).await, "", "{case}");
        let body = text(response).await;
        if let Some(expected) = line[6].as_str() {
            assert_eq!(body, expected, "{case}");
        }
        let hash = Sha256::digest(&body);
        let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hash, line[5], "{case} {body}");
        cases += 1;
    }
    println!("{name}: {cases} cases");
    assert!(cases >= 4);
}

/// `AREA_BUSINESSES_1_DB="$(fleetdb area-businesses-1)"`; its tables are emptied. Also needs the joined
/// `linked_seller` (shared:lib#26).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answers_are_those_of_typescript() {
    let all = include_str!("../../tests/fixtures/area-businesses-1-route.jsonl");
    replay(all, "route", None).await;
    let allowed = include_str!("../../tests/fixtures/area-businesses-1-allow.jsonl");
    replay(
        allowed,
        "allow",
        Some("two@example.test,three@example.test"),
    )
    .await;
}
