//! Expected values from `oracle/route.ts`: the TypeScript route on a throwaway database, with AccessTrade not there.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{self, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::shop_goods::tests::load_functions;

const CASES: &str = include_str!("../../tests/fixtures/area-cron-affiliate-prices-1.jsonl");
/// Nothing listens here: a call to AccessTrade is refused before it starts, one to the bridge or the database fails.
const NOWHERE: &str = "http://127.0.0.1:9";

fn lines() -> impl Iterator<Item = Value> {
    CASES
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
}

fn database(url: &str) -> Db {
    let config = DbConfig::new(url).unwrap();
    Db::open(&config.role_check(RoleCheck::Off)).unwrap()
}

fn cx(db: Db, bridge: &str, case: &Value) -> Cx {
    let env = case["env"].as_object().unwrap().iter();
    let secret = case["secret"].as_str().map(|s| ("CRON_SECRET", s));
    let settings = env
        .map(|(name, value)| (name.as_str(), value.as_str().unwrap()))
        .chain(secret)
        .map(|(name, value)| (name.to_owned(), value.to_owned()));
    Cx {
        db,
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(bridge, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

async fn ask(
    cx: &Cx,
    method: Method,
    query: Option<&str>,
    authorization: Option<&str>,
) -> Response {
    // What an address cannot carry raw arrives encoded on both sides.
    let query = query.map(|q| q.replace('\u{280}', "%CA%80"));
    let uri = query.map_or_else(|| PATH.to_owned(), |q| format!("{PATH}?{q}"));
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = authorization {
        // HTTP drops the space around a header's value before either server sees it.
        let value = value.trim_matches([' ', '\t']);
        request = request.header(header::AUTHORIZATION, value.as_bytes());
    }
    let service = any_service(routes().with_state(cx.clone()));
    Handler::call(service, request.body(Body::empty()).unwrap(), ()).await
}

async fn answer(cx: &Cx, case: &Value) -> (u16, String) {
    let query = case["query"].as_str();
    let response = ask(cx, Method::GET, query, case["header"].as_str()).await;
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// The text of a call that fails belongs to the runtime; only that there is one is compared.
fn without_network_words(expected: &str, got: String) -> String {
    if !expected.contains(r#""error":"no network""#) {
        return got;
    }
    let mut body: Value = serde_json::from_str(&got).unwrap();
    for line in body["results"].as_array_mut().unwrap() {
        if line["error"].is_string() {
            line["error"] = json!("no network");
        }
    }
    body.to_string()
}

/// Cases that end before the first question to the database.
fn needs_no_database(case: &Value) -> bool {
    let body = case["body"].as_str().unwrap();
    let early = matches!(case["status"].as_u64(), Some(400 | 401));
    let walks_nothing = case["env"].get("ACCESSTRADE_KEY").is_none()
        && body.contains(r#""skipped":"no_campaigns""#);
    early || walks_nothing
}

#[tokio::test]
async fn who_may_start_it_as_typescript() {
    let db = database("postgresql://nobody@127.0.0.1:9/none");
    let mut cases = 0;
    for case in lines().filter(needs_no_database) {
        let got = answer(&cx(db.clone(), NOWHERE, &case), &case).await;
        let body = case["body"].as_str().unwrap().to_owned();
        let status = u16::try_from(case["status"].as_u64().unwrap()).unwrap();
        assert_eq!(got, (status, body), "{case}");
        cases += 1;
    }
    assert!(cases > 100, "{cases}");
}

#[tokio::test]
async fn only_get_starts_it() {
    let db = database("postgresql://nobody@127.0.0.1:9/none");
    // With a key and a campaign a run would ask the database, which is not there.
    let env = json!({ "ACCESSTRADE_KEY": "k", "ACCESSTRADE_CAMPAIGNS": "cellphones_cps" });
    for secret in [json!("cron-secret"), json!(null)] {
        let cx = cx(
            db.clone(),
            NOWHERE,
            &json!({ "env": env, "secret": secret }),
        );
        for header in [Some("Bearer cron-secret"), None] {
            for method in [
                Method::HEAD,
                Method::POST,
                Method::PUT,
                Method::DELETE,
                Method::PATCH,
            ] {
                let response = ask(&cx, method.clone(), None, header).await;
                assert_eq!(response.status(), 405, "{method}");
            }
            let response = ask(&cx, Method::OPTIONS, None, header).await;
            assert_eq!(response.status(), 204);
        }
    }
}

/// The two tests with a database empty the same tables.
static ONE_DATABASE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Next's purge door: says yes to everything and keeps the pages it was asked for.
async fn purge_door() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"]}") {
                let mut piece = [0; 65536];
                let Ok(size @ 1..) = stream.read(&mut piece).await else {
                    break;
                };
                got.extend_from_slice(&piece[..size]);
            }
            let got = String::from_utf8(got).unwrap();
            let body: Value = serde_json::from_str(got.split_once("\r\n\r\n").unwrap().1).unwrap();
            let paths = body["paths"].as_array().unwrap().iter();
            let patterns = body["patterns"].as_array().unwrap().iter();
            let patterns = patterns.map(|p| {
                format!(
                    "{} {}",
                    p["path"].as_str().unwrap(),
                    p["type"].as_str().unwrap()
                )
            });
            let paths = paths.map(|p| p.as_str().unwrap().to_owned());
            kept.lock().unwrap().extend(paths.chain(patterns));
            let yes = b"HTTP/1.1 200 X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(yes).await;
        }
    });
    (base, asked)
}

fn throwaway() -> String {
    let url = std::env::var("ENO_AFFILIATE_PRICES_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

/// The rows of `oracle/route.ts`.
async fn fill(connection: &mut PgConnection, case: &Value) {
    const EMPTY: &str =
        r#"TRUNCATE "Listing", "Seller", "Profile", "Category", "PartnerPurchaseLink" CASCADE"#;
    sqlx::query(EMPTY).execute(&mut *connection).await.unwrap();
    sqlx::query(r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color) VALUES ('c1', 'x', 'x', 'x', 'i', 'c')"#)
        .execute(&mut *connection)
        .await
        .unwrap();
    for seller in case["sellers"].as_array().unwrap() {
        sqlx::query(r#"INSERT INTO "Seller" (id, name, "officialPartner") VALUES ($1, $2, true)"#)
            .bind(seller[0].as_str().unwrap())
            .bind(seller[1].as_str().unwrap())
            .execute(&mut *connection)
            .await
            .unwrap();
    }
    for row in case["rows"].as_array().unwrap() {
        sqlx::query(
            r#"INSERT INTO "Listing" (id, "sellerId", "externalId", price, status, condition, title, description, location, city, images, "categoryId", "updatedAt")
               VALUES ($1, $2, $3, 100, $4, 'used', $1, 'd', 'l', 'c', '[]', 'c1', (now() AT TIME ZONE 'utc') - make_interval(hours => $5))"#,
        )
        .bind(row[0].as_str().unwrap())
        .bind(row[1].as_str().unwrap())
        .bind(row[2].as_str())
        .bind(row[3].as_str().unwrap())
        .bind(i32::try_from(row[4].as_i64().unwrap()).unwrap())
        .execute(&mut *connection)
        .await
        .unwrap();
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let url = throwaway();
    let _one = ONE_DATABASE.lock().await;
    let db = database(&url);
    load_functions(&url).await;
    let mut connection = PgConnection::connect(&url).await.unwrap();
    let (bridge, asked) = purge_door().await;
    let mut cases = 0;
    for case in lines() {
        fill(&mut connection, &case).await;
        let (status, body) = answer(&cx(db.clone(), &bridge, &case), &case).await;
        let expected = case["body"].as_str().unwrap();
        assert_eq!(
            u64::from(status),
            case["status"].as_u64().unwrap(),
            "{case} {body}"
        );
        assert_eq!(without_network_words(expected, body), expected, "{case}");
        let left: Vec<(String, String)> =
            sqlx::query_as(r#"SELECT id, status::text FROM "Listing" ORDER BY id"#)
                .fetch_all(&mut connection)
                .await
                .unwrap();
        assert_eq!(json!(left), case["left"], "{case}");
        let mut pages = std::mem::take(&mut *asked.lock().unwrap());
        pages.sort();
        pages.dedup();
        assert_eq!(json!(pages), case["pages"], "{case}");
        cases += 1;
    }
    assert!(cases > 180, "{cases}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_night_ends_when_the_caller_has_gone() {
    let url = throwaway();
    let _one = ONE_DATABASE.lock().await;
    let db = database(&url);
    load_functions(&url).await;
    let mut connection = PgConnection::connect(&url).await.unwrap();
    // No key: the night only reads the storefront and refreshes its pages.
    let case = json!({
        "secret": "cron-secret",
        "env": { "ACCESSTRADE_CAMPAIGNS": "cellphones_cps" },
        "sellers": [["cmt78nvif0000gpq48kvzmxjw", "CellphoneS"]],
        "rows": [["a", "cmt78nvif0000gpq48kvzmxjw", "e1", "active", 1]],
    });
    fill(&mut connection, &case).await;
    let (bridge, asked) = purge_door().await;
    let cx = cx(db.clone(), &bridge, &case);
    let mut holder = PgConnection::connect(&url).await.unwrap();
    let mut lock = holder.begin().await.unwrap();
    sqlx::query(r#"LOCK TABLE "Seller" IN ACCESS EXCLUSIVE MODE"#)
        .execute(&mut *lock)
        .await
        .unwrap();
    let request = ask(&cx, Method::GET, None, Some("Bearer cron-secret"));
    let left = tokio::time::timeout(Duration::from_millis(500), request).await;
    assert!(left.is_err(), "the lock holds the night");
    assert!(asked.lock().unwrap().is_empty());
    lock.rollback().await.unwrap();
    for _ in 0..200 {
        if !asked.lock().unwrap().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the night was dropped with its caller");
}
