//! Expected values from `oracle/route.ts`: the TypeScript route on a throwaway database. No case reaches a shop: every row
//! lacks a page address, a sku or a model (the night itself is held to TypeScript by `new_apple_night_tests.rs`).
//!
//! The ignored ones: `ENO_CRON_NEW_APPLE_DB="$(fleetdb area-cron-new-apple-1)"`, which is emptied. They need
//! `apply_stock_reconcile` of `affiliate_price_refresh.rs`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_base::eno_run_partners::ENO_RUN_PARTNERS;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{self, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_listings::new_apple::NEW_APPLE_SHOPS;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::shop_goods::tests::load_functions;

const ASKS: &str = include_str!("../../tests/fixtures/area-cron-new-apple-1-asks.jsonl");
const ROWS: &str = include_str!("../../tests/fixtures/area-cron-new-apple-1-rows.jsonl");

fn recorded(fixture: &str) -> impl Iterator<Item = Value> {
    fixture
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
}

fn database(url: &str) -> Db {
    Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

fn cx(db: Db, next: &str, secret: Option<&str>) -> Cx {
    let secret = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(secret)),
    }
}

/// A database and a Next that are not there.
fn nowhere() -> Cx {
    let db = database("postgresql://nobody@127.0.0.1:9/none");
    cx(db, "http://127.0.0.1:9", Some("cron-secret"))
}

async fn ask(
    cx: &Cx,
    method: Method,
    query: Option<&str>,
    authorization: Option<&str>,
) -> Response {
    let uri = match query {
        Some(query) => format!("{PATH}?{query}"),
        None => PATH.to_owned(),
    };
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = authorization {
        request = request.header(header::AUTHORIZATION, value);
    }
    let request = request.body(Body::empty()).unwrap();
    any_service(routes().with_state(cx.clone()))
        .call(request, ())
        .await
}

async fn read(response: Response) -> (u16, String, String) {
    let status = response.status().as_u16();
    let kind = response.headers().get(header::CONTENT_TYPE);
    let kind = kind.map_or("", |kind| kind.to_str().unwrap()).to_owned();
    let body = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap(), kind)
}

async fn answers_as_recorded(cx: &Cx, case: &Value) {
    let query = case["query"].as_str();
    let response = ask(cx, Method::GET, query, case["header"].as_str()).await;
    let (status, body, kind) = read(response).await;
    assert_eq!(
        json!([status, body]),
        json!([case["status"], case["body"]]),
        "{case}"
    );
    // Next sends the type alone; `eno_guard` adds the charset for every route.
    assert!(kind.starts_with("application/json"), "{case} {kind}");
}

#[tokio::test]
async fn refusals_as_typescript() {
    let mut cases = 0;
    for case in recorded(ASKS).filter(|case| [400, 401].contains(&case["status"].as_u64().unwrap()))
    {
        let db = database("postgresql://nobody@127.0.0.1:9/none");
        let cx = cx(db, "http://127.0.0.1:9", case["secret"].as_str());
        answers_as_recorded(&cx, &case).await;
        cases += 1;
    }
    assert!(cases > 85, "{cases}");
}

#[test]
fn a_dry_run_is_asked_as_typescript_reads_it() {
    let mut cases = 0;
    // Every query that came with the right secret: 400 there means a dry run was asked.
    for case in recorded(ASKS).filter(|case| case["header"] == "Bearer cron-secret") {
        let Some(query) = case["query"].as_str() else {
            continue;
        };
        assert_eq!(asks_for_dry_run(query), case["status"] == 400, "{query}");
        cases += 1;
    }
    assert!(cases > 30, "{cases}");
}

#[tokio::test]
async fn only_a_get_with_the_secret_runs() {
    let cx = nowhere();
    let right = Some("Bearer cron-secret");
    let (status, body, _) = read(ask(&cx, Method::HEAD, None, right).await).await;
    assert_eq!((status, body.as_str()), (405, ""));
    for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
        let (status, body, _) = read(ask(&cx, method, None, right).await).await;
        assert_eq!((status, body.as_str()), (405, ""));
    }
    let options = ask(&cx, Method::OPTIONS, None, None).await;
    assert_eq!(options.status(), 204);
    assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");
}

#[tokio::test]
async fn a_database_that_is_not_there_is_a_500() {
    let response = ask(&nowhere(), Method::GET, None, Some("Bearer cron-secret")).await;
    let (status, body, _) = read(response).await;
    assert_eq!(
        (status, body.as_str()),
        (500, r#"{"error":"internal_error"}"#)
    );
}

/// The line goes to the stderr of the process, so the test starts itself again and reads it there.
#[tokio::test]
async fn an_error_is_logged_when_the_caller_has_left() {
    const NAME: &str = "routes::cron_new_apple::tests::an_error_is_logged_when_the_caller_has_left";
    const CHILD: &str = "ENO_CRON_CALLER_LEFT";
    if std::env::var_os(CHILD).is_none() {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([NAME, "--exact"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let (said, log) = (
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr),
        );
        assert!(said.contains("1 passed"), "{said}{log}");
        assert_eq!(log.matches("route.unhandled").count(), 1, "{log}");
        return;
    }
    // A database that takes the call and breaks it off once the caller has left.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (left, gone) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let call = listener.accept();
        let _ = gone.recv();
        drop(call);
    });
    let cx = cx(
        database(&format!("postgresql://postgres@{address}/none")),
        "http://127.0.0.1:9",
        Some("cron-secret"),
    );
    let call = ask(&cx, Method::GET, None, Some("Bearer cron-secret"));
    let answer = tokio::time::timeout(Duration::from_millis(300), call).await;
    assert!(answer.is_err());
    left.send(()).unwrap();
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
}

/// The body of every request that reached the stand-in for Next.
type Asked = Arc<Mutex<Vec<Value>>>;

/// Answers every purge with `status`, after `wait`.
async fn next(status: u16, wait: Duration) -> (String, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Asked::default();
    let seen = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            let mut part = [0; 4096];
            let body = loop {
                let n = stream.read(&mut part).await.unwrap_or(0);
                got.extend_from_slice(&part[..n]);
                let text = String::from_utf8_lossy(&got);
                let body = text.split_once("\r\n\r\n");
                let body = body.and_then(|(_, body)| serde_json::from_str::<Value>(body).ok());
                if body.is_some() || n == 0 {
                    break body;
                }
            };
            seen.lock().unwrap().extend(body);
            tokio::time::sleep(wait).await;
            let answer =
                format!("HTTP/1.1 {status} X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    (base, asked)
}

async fn own_database() -> Db {
    let url = std::env::var("ENO_CRON_NEW_APPLE_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    load_functions(&url).await;
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    Db::connect(&config).await.unwrap()
}

/// `TRUNCATE` and `ALTER`, which [`Db`] does not take.
async fn run(sql: &str) {
    let url = std::env::var("ENO_CRON_NEW_APPLE_DB").unwrap();
    let mut own = PgConnection::connect(&url).await.unwrap();
    let query = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()));
    query.execute(&mut own).await.unwrap();
}

async fn insert(db: &Db, table: &str, rows: Vec<Value>) {
    let Some(first) = rows.first() else { return };
    let names: Vec<String> = first.as_object().unwrap().keys().cloned().collect();
    let names = format!("\"{}\"", names.join("\", \""));
    let sql = format!(
        r#"INSERT INTO "{table}" ({names}) SELECT {names} FROM jsonb_populate_recordset(NULL::"{table}", $1::jsonb)"#
    );
    let query = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(json!(rows).to_string());
    query.execute(db.one_write()).await.unwrap();
}

/// The rows of a case, as `oracle/route.ts` wrote them.
async fn seed(db: &Db, case: &Value) {
    let tables =
        r#""Listing", "Seller", "Profile", "Category", "PartnerPurchaseLink", "Conversation""#;
    run(&format!("TRUNCATE {tables} CASCADE")).await;
    let now = DbTime::now().millis();
    let ago = |hours: i64| {
        let at = DbTime::from_millis(now - hours * 3_600_000).unwrap();
        at.to_string().trim_end_matches('Z').to_owned()
    };
    let seller_of = |shop: &Value| {
        let shop = shop.as_i64().and_then(|shop| usize::try_from(shop).ok());
        shop.map_or("other", |shop| NEW_APPLE_SHOPS[shop].seller_id)
    };

    let mut profiles = Vec::new();
    let mut sellers = Vec::new();
    for (at, seller) in case["sellers"].as_array().unwrap().iter().enumerate() {
        let (id, how) = (seller_of(&seller[0]), seller[1].as_str().unwrap());
        let own = ENO_RUN_PARTNERS.iter().find(|p| p.seller_id == id).unwrap();
        let owner = match how {
            "nobody" => None,
            "wrong" => Some(format!("00000000-0000-4000-8000-00000000000{at}")),
            _ => Some(own.owner_profile_id.to_owned()),
        };
        if let Some(owner) = &owner {
            let token = format!("u{at}");
            profiles.push(json!({ "id": owner, "unsubscribeToken": token, "updatedAt": ago(1) }));
        }
        let name = format!("s{}", seller[0]);
        sellers.push(json!({ "id": id, "name": name, "ownerId": owner, "officialPartner": how != "unofficial" }));
    }
    sellers
        .push(json!({ "id": "other", "name": "other", "ownerId": null, "officialPartner": false }));
    insert(db, "Profile", profiles).await;
    let category =
        json!({ "id": "c1", "name": "x", "nameVi": "x", "slug": "x", "icon": "i", "color": "c" });
    insert(db, "Category", vec![category]).await;
    insert(db, "Seller", sellers).await;

    let rows = case["rows"].as_array().unwrap();
    let listings = rows.iter().map(|r| {
        json!({
            "id": r[0], "sellerId": seller_of(&r[1]), "externalId": r[2], "price": r[3], "status": r[4], "model": r[5],
            "title": r[0], "description": "d", "location": "l", "city": "c", "images": "[]", "categoryId": "c1",
            "updatedAt": ago(500),
        })
    });
    insert(db, "Listing", listings.collect()).await;
    let links = rows.iter().filter(|r| !r[6].is_null()).map(
        |r| json!({ "listingId": r[0], "url": r[6], "updatedAt": ago(r[7].as_i64().unwrap()) }),
    );
    insert(db, "PartnerPurchaseLink", links.collect()).await;
}

/// One test, so that no two empty the database at once.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_route_on_a_database() {
    let db = own_database().await;
    nights_as_typescript(&db).await;
    a_refused_refresh_is_a_500(&db).await;
    a_caller_that_hangs_up_does_not_stop_the_night(&db).await;
}

/// Status, body, refreshed pages and rows left.
async fn nights_as_typescript(db: &Db) {
    let authorized =
        recorded(ASKS).filter(|case| [200, 500, 502].contains(&case["status"].as_u64().unwrap()));
    let mut cases = 0;
    for case in authorized.chain(recorded(ROWS)) {
        seed(db, &case).await;
        let (base, asked) = next(200, Duration::ZERO).await;
        let cx = cx(db.clone(), &base, case["secret"].as_str());
        let broken = case["broken"] == true;
        if broken {
            run(r#"ALTER TABLE "Listing" RENAME TO "Listing_gone""#).await;
        }
        answers_as_recorded(&cx, &case).await;
        if broken {
            run(r#"ALTER TABLE "Listing_gone" RENAME TO "Listing""#).await;
        }

        let mut pages: Vec<String> = asked
            .lock()
            .unwrap()
            .iter()
            .flat_map(|body| serde_json::from_value::<Vec<String>>(body["paths"].clone()).unwrap())
            .collect();
        pages.sort();
        pages.dedup();
        assert_eq!(json!(pages), case["pages"], "{case}");
        let left: Vec<(String, String)> =
            sqlx::query_as(r#"SELECT id, status FROM "Listing" ORDER BY id"#)
                .fetch_all(db)
                .await
                .unwrap();
        assert_eq!(json!(left), case["left"], "{case}");
        cases += 1;
    }
    assert!(cases > 55, "{cases}");
}

/// Two shops with a row that nobody has confirmed for a week: each asks for a refresh of its pages.
fn two_stale() -> Value {
    let row = |shop: i32| {
        json!([
            format!("s{shop}"),
            shop,
            "new:1",
            1,
            "active",
            "iPhone 18 Pro Max",
            null,
            0
        ])
    };
    json!({ "sellers": [[0, "ok"], [1, "ok"], [2, "ok"]], "rows": [row(0), row(1)] })
}

async fn sold(db: &Db) -> i64 {
    sqlx::query_scalar(r#"SELECT count(*) FROM "Listing" WHERE status = 'sold'"#)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn a_refused_refresh_is_a_500(db: &Db) {
    seed(db, &two_stale()).await;
    let (base, _) = next(400, Duration::ZERO).await;
    let cx = cx(db.clone(), &base, Some("cron-secret"));
    let response = ask(&cx, Method::GET, None, Some("Bearer cron-secret")).await;
    let (status, body, _) = read(response).await;
    assert_eq!(
        (status, body.as_str()),
        (500, r#"{"error":"internal_error"}"#)
    );
    assert_eq!(sold(db).await, 2);
}

async fn a_caller_that_hangs_up_does_not_stop_the_night(db: &Db) {
    seed(db, &two_stale()).await;
    let (base, asked) = next(200, Duration::from_millis(500)).await;
    let cx = cx(db.clone(), &base, Some("cron-secret"));
    let call = ask(&cx, Method::GET, None, Some("Bearer cron-secret"));
    // Gone while the first shop waits for Next.
    assert!(
        tokio::time::timeout(Duration::from_millis(250), call)
            .await
            .is_err()
    );
    for _ in 0..100 {
        if asked.lock().unwrap().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(asked.lock().unwrap().len(), 2);
    assert_eq!(sold(db).await, 2);
}
