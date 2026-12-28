//! Expected answers and rows are those of the TypeScript route on the same seed (`oracle/run.ts`).
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, StatusCode, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::sqlx::{self, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::Value;

use super::{PATH, routes};

/// One statement a line; the `base` case is its first lines.
const SEED: &str = include_str!("../../tests/fixtures/area-cron-price-stats-1-seed.sql");
const CASES: &str = include_str!("../../tests/fixtures/area-cron-price-stats-1.jsonl");
/// What TypeScript answers to a query, over a database that refuses every statement.
const DRY: &str = include_str!("../../tests/fixtures/area-cron-price-stats-1-dry.jsonl");
const WORD: &str = "Bearer sekret";

fn cx(db: Db, settings: &[(&str, &str)]) -> Cx {
    let settings = settings
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

async fn ask(cx: &Cx, method: Method, authorization: Option<&str>) -> (StatusCode, String) {
    ask_with(cx, method, None, authorization).await
}

async fn ask_with(
    cx: &Cx,
    method: Method,
    query: Option<&str>,
    authorization: Option<&str>,
) -> (StatusCode, String) {
    let uri = query.map_or_else(|| PATH.to_owned(), |query| format!("{PATH}?{query}"));
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(word) = authorization {
        request = request.header(header::AUTHORIZATION, word);
    }
    let request = request.body(Body::empty()).unwrap();
    let answer = any_service(routes().with_state(cx.clone()))
        .call(request, ())
        .await;
    let status = answer.status();
    let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// Refused before anything is asked of the database: there is none at this address.
#[tokio::test]
async fn refuses_before_anything_runs() {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none")
        .unwrap()
        .role_check(RoleCheck::Off);
    let nowhere = Db::open(&config).unwrap();
    let set = cx(nowhere.clone(), &[("CRON_SECRET", "sekret")]);
    for word in [
        None,
        Some(""),
        Some("Bearer"),
        Some("bearer sekret"),
        Some("sekret"),
        Some("Basic sekret"),
        Some("Bearer sekre"),
        Some("Bearer sekrets"),
        Some("Bearer Bearer"),
    ] {
        let answer = ask(&set, Method::GET, word).await;
        assert_eq!(
            answer,
            (
                StatusCode::UNAUTHORIZED,
                r#"{"error":"forbidden"}"#.to_owned()
            ),
            "{word:?}"
        );
    }
    for secret in [&[][..], &[("CRON_SECRET", "")][..]] {
        let unset = cx(nowhere.clone(), secret);
        for word in ["Bearer ", "Bearer anything"] {
            let (status, _) = ask(&unset, Method::GET, Some(word)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
    }
    for (method, word) in [
        (Method::HEAD, Some(WORD)),
        (Method::HEAD, None),
        (Method::POST, Some(WORD)),
    ] {
        let (status, _) = ask(&set, method.clone(), word).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{method}");
    }
    let (status, _) = ask(&set, Method::OPTIONS, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

/// This job has no dry run: whoever asks for one, however it is spelt, gets a 400 and no run. The answers are those of `oracle/dry.ts`;
/// a run that starts ends as `internal_error` here, for there is no database.
#[tokio::test]
async fn a_dry_run_is_refused_as_typescript_does() {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none")
        .unwrap()
        .role_check(RoleCheck::Off);
    let cx = cx(Db::open(&config).unwrap(), &[("CRON_SECRET", "sekret")]);
    let (mut refused, mut ran) = (0, 0);
    for line in DRY.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let word = case["secret"].as_str().unwrap();
        let (status, body) = ask_with(&cx, Method::GET, case["query"].as_str(), Some(word)).await;
        assert_eq!(u64::from(status.as_u16()), case["status"], "{case}");
        assert_eq!(body, case["body"].as_str().unwrap(), "{case}");
        refused += usize::from(case["ran"] == false);
        ran += usize::from(case["ran"] == true);
    }
    assert!(refused > 20 && ran > 10, "{refused} refused, {ran} ran");
}

/// The database twice: as the route has it, and a plain connection that seeds it.
async fn db() -> (Db, PgConnection) {
    let url = std::env::var("ENO_TEST_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let db = Db::connect(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off))
        .await
        .unwrap();
    (db, PgConnection::connect(&url).await.unwrap())
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_leaves_rows_as_the_typescript_does() {
    let (db, mut seeding) = db().await;
    let seed: Vec<&str> = SEED.lines().collect();
    let mut seen = 0;
    for line in CASES.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let name = case["name"].as_str().unwrap();
        let rows = case["rows"]
            .as_u64()
            .map_or(seed.len(), |rows| usize::try_from(rows).unwrap());
        sqlx::raw_sql(
            r#"TRUNCATE "PriceStat", "Listing", "Category", "Seller", "Profile" CASCADE"#,
        )
        .execute(&mut seeding)
        .await
        .unwrap();
        let all = seed[..rows].join("\n");
        sqlx::raw_sql(sqlx::AssertSqlSafe(all))
            .execute(&mut seeding)
            .await
            .unwrap();

        let cx = cx(
            db.clone(),
            &[
                ("CRON_SECRET", "sekret"),
                ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
                ("HIDDEN_DESK_OWNER_EMAILS", case["hidden"].as_str().unwrap()),
                (
                    "MARKETPLACE_ALLOWED_OWNER_EMAILS",
                    case["allowed"].as_str().unwrap(),
                ),
            ],
        );
        let (status, body) = ask(&cx, Method::GET, Some(WORD)).await;
        assert_eq!(u64::from(status.as_u16()), case["status"], "{name}");
        assert_eq!(body, case["body"].as_str().unwrap(), "{name}");

        let stats: Vec<(String, String, String, i32, i32, i32, i32)> = sqlx::query_as(
            r#"SELECT "brandSlug", model, segment, n, p25, median, p75 FROM "PriceStat"
               ORDER BY "brandSlug" COLLATE "C", model COLLATE "C", segment COLLATE "C""#,
        )
        .fetch_all(&db)
        .await
        .unwrap();
        assert_eq!(
            serde_json::to_value(stats).unwrap(),
            case["stats"],
            "{name}"
        );
        let positions: Vec<(String, String)> = sqlx::query_as(
            r#"SELECT id, "marketPosition" FROM "Listing" WHERE "marketPosition" IS NOT NULL
               ORDER BY id COLLATE "C""#,
        )
        .fetch_all(&db)
        .await
        .unwrap();
        assert_eq!(
            serde_json::to_value(positions).unwrap(),
            case["positions"],
            "{name}"
        );
        seen += 1;
    }
    assert_eq!(seen, 5);
}
