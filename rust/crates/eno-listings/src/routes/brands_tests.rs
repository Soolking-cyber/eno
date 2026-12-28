//! `fixtures/area-brands-1-routes.json`: what the TypeScript GET of `/api/brands` and `/api/brands/[slug]/models` answered on these rows
//! (`oracle/routes.ts`). A long body is kept as the start of its SHA-256.

#![allow(clippy::unwrap_used)]

use axum::body::to_bytes;
use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};

use super::*;
use crate::routes::brands_slug_models;

const FIXTURE: &str = include_str!("../../tests/fixtures/area-brands-1-routes.json");

/// The database tests of the three routes share one database.
pub(crate) static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `AREA_BRANDS_1_DB="$(fleetdb area-brands-1)"`: it is emptied.
pub(crate) async fn empty_database() -> (Db, PgConnection) {
    let url = std::env::var("AREA_BRANDS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::query(r#"TRUNCATE "Listing", "Brand", "Seller", "Profile", "Category" CASCADE"#)
        .execute(&mut admin)
        .await
        .unwrap();
    (db, admin)
}

fn scope(db: &Db, desk: &str) -> EditionScope {
    let env = |name: &str| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some(desk.to_owned()),
        _ => None,
    };
    EditionScope::new(db.clone(), &EditionConfig::from_env(env).unwrap())
}

#[test]
fn limit_as_javascript_reads_it() {
    let cases = [
        (None, 60),
        (Some(""), 60),
        (Some("0"), 60),
        (Some("abc"), 60),
        (Some("-5"), 1),
        (Some("0.5"), 1),
        (Some("1.5"), 1),
        (Some("-Infinity"), 1),
        (Some("Infinity"), 200),
        (Some("1e3"), 200),
        (Some("0x10"), 16),
        (Some(" 7 "), 7),
    ];
    for (raw, limit) in cases {
        assert_eq!(brand_limit(raw), limit, "{raw:?}");
    }
}

/// Runs the recorded requests of one of the two routes on the recorded rows.
async fn compare(db: &Db, admin: &mut PgConnection, models: bool, at_least: usize) {
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    for statement in fixture["sql"].as_array().unwrap() {
        let rows = &fixture["seed"][statement[0].as_str().unwrap()];
        sqlx::query(sqlx::AssertSqlSafe(statement[1].as_str().unwrap()))
            .bind(rows)
            .execute(&mut *admin)
            .await
            .unwrap();
    }

    let scope = scope(db, "desk@desk.test");
    let cases = fixture["cases"].as_array().unwrap();
    let mut wrong = Vec::new();
    let mut n = 0;
    for case in cases.iter().filter(|c| c["slug"].is_string() == models) {
        n += 1;
        // A NUL reaches the server as `%00` in both.
        let query = case["q"].as_str().unwrap();
        let response = match case["slug"].as_str() {
            None => {
                let read = read(db, &scope, Some(query)).await;
                answer("/api/brands", CACHE, read)
            }
            Some(slug) => brands_slug_models::answer_for(db, &scope, slug, Some(query)).await,
        };
        let status = response.status().as_u16();
        let header = |name: &str| {
            let value = response.headers().get(name);
            value.map(|value| value.to_str().unwrap().to_owned())
        };
        let (cache, kind) = (header("cache-control"), header("content-type"));
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let same_body = match case["body"].as_str() {
            Some(expected) => body == expected.as_bytes(),
            None => {
                let hash = Sha256::digest(&body);
                let short: String = hash[..8].iter().map(|b| format!("{b:02x}")).collect();
                case["sha"] == short.as_str()
            }
        };
        if !same_body
            || case["status"] != status
            || case["cache"].as_str() != cache.as_deref()
            || case["type"].as_str() != kind.as_deref()
        {
            let start: String = String::from_utf8_lossy(&body).chars().take(300).collect();
            wrong.push(format!("{case}\n  got {status} {cache:?} {kind:?} {start}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(n >= at_least, "{n}");
}

/// Does not need the drawings of the brands.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn models_answer_as_typescript() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = empty_database().await;
    compare(&db, &mut admin, true, 71).await;
    drop(brands_slug_models::routes(scope(&db, "desk@desk.test")));
}

#[tokio::test]
#[ignore = "needs a throwaway database; waits for the drawings of eno_base::brand_icons::icon_path_for_slug"]
async fn brands_answer_as_typescript() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = empty_database().await;
    compare(&db, &mut admin, false, 84).await;

    // A desk that resolves to no seller: nothing is served (TypeScript throws).
    let none = self::scope(&db, "nobody@desk.test");
    let response = answer(
        "/api/brands",
        CACHE,
        read(&db, &none, Some("category=all")).await,
    );
    assert_eq!(response.status().as_u16(), 500);
    assert!(response.headers().get("cache-control").is_none());

    // The router can be built: the path is one axum takes.
    drop(routes(none));
}
