//! Expected values from `oracle/route.ts`: the TypeScript route on a throwaway database. No case reaches a shop.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, StatusCode, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{self, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::shop_goods::tests::load_functions;

const RECORDED: &str = include_str!("../../tests/fixtures/area-cron-affiliate-crawl-1.jsonl");

fn recorded() -> impl Iterator<Item = Value> {
    RECORDED
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
}

fn database(url: &str) -> Db {
    Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

fn cx(db: Db, next: &str, case: &Value) -> Cx {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let env = case["env"].as_object().unwrap().iter();
    let mut config: Vec<(String, String)> = env.map(|(k, v)| (k.clone(), text(v))).collect();
    config.push(("CRON_SECRET".to_owned(), text(&case["secret"])));
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(config)),
    }
}

/// A database and a Next that are not there.
fn nowhere(case: &Value) -> Cx {
    let db = database("postgresql://nobody@127.0.0.1:9/none");
    cx(db, "http://127.0.0.1:9", case)
}

async fn read(response: Response) -> (u16, String, String) {
    let status = response.status().as_u16();
    let kind = response.headers().get(header::CONTENT_TYPE);
    let kind = kind.map_or("", |kind| kind.to_str().unwrap()).to_owned();
    let body = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap(), kind)
}

async fn ask(cx: &Cx, method: Method, case: &Value) -> Response {
    let uri = match case["query"].as_str() {
        Some(query) => format!("{PATH}?{query}"),
        None => PATH.to_owned(),
    };
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = case["header"].as_str() {
        request = request.header(header::AUTHORIZATION, value);
    }
    let request = request.body(Body::empty()).unwrap();
    any_service(routes().with_state(cx.clone()))
        .call(request, ())
        .await
}

#[tokio::test]
async fn refusals_as_typescript() {
    let mut cases = 0;
    for case in recorded().filter(|case| [400, 401].contains(&case["status"].as_u64().unwrap())) {
        let (status, body, kind) = read(ask(&nowhere(&case), Method::GET, &case).await).await;
        assert_eq!(u64::from(status), case["status"], "{case}");
        assert_eq!(body, case["body"].as_str().unwrap(), "{case}");
        assert_eq!(kind, eno_guard::JSON_CONTENT_TYPE, "{case}");
        cases += 1;
    }
    assert_eq!(cases, 97);
}

/// HEAD with the right word starts nothing: the night would fail loudly here.
#[tokio::test]
async fn get_alone_starts_a_night() {
    let case = json!({ "env": {}, "secret": "word", "header": "Bearer word" });
    let cx = nowhere(&case);
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
        (Method::OPTIONS, 204),
    ] {
        let response = ask(&cx, method.clone(), &case).await;
        assert_eq!(response.status().as_u16(), status, "{method}");
    }
}

#[tokio::test]
async fn the_answer_of_a_night() {
    let db = database("postgresql://nobody@127.0.0.1:9/none");
    for (status, body, text) in [
        (
            StatusCode::OK,
            json!({ "ok": true, "results": [], "skipped": "no_campaigns" }),
            r#"{"ok":true,"results":[],"skipped":"no_campaigns"}"#,
        ),
        (
            StatusCode::BAD_GATEWAY,
            json!({ "ok": false, "failed": 1, "blocked": 0, "results": [{ "campaign": "é", "error": "x" }] }),
            r#"{"ok":false,"failed":1,"blocked":0,"results":[{"campaign":"é","error":"x"}]}"#,
        ),
    ] {
        let night = async move { NightAnswer { status, body } };
        let (got, body, kind) = read(answer(&db, night).await.unwrap()).await;
        assert_eq!(
            (got, body.as_str(), kind.as_str()),
            (status.as_u16(), text, eno_guard::JSON_CONTENT_TYPE)
        );
    }
}

#[tokio::test]
async fn a_night_that_breaks_is_an_internal_error() {
    let db = database("postgresql://nobody@127.0.0.1:9/none");
    let night = async { panic!("broken") };
    let refused = answer(&db, night).await.unwrap_err();
    let (status, body, _) = read(refused.into_response()).await;
    assert_eq!(
        (status, body.as_str()),
        (500, r#"{"error":"internal_error"}"#)
    );
}

/// What the process writes to stderr while this one test runs: the logger writes there itself, past the test harness.
fn logged_by(test: &str) -> Vec<Value> {
    let (_, module) = module_path!().split_once("::").unwrap();
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("{module}::{test}"), "--nocapture"])
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    let text = String::from_utf8(run.stderr).unwrap();
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// `route()` logs `op`, `path` and `method` beside the error; alerts look for the `op`.
#[test]
fn a_night_that_breaks_is_logged_as_typescript_does() {
    let lines = logged_by("a_night_that_breaks_is_an_internal_error");
    assert_eq!(lines.len(), 1, "{lines:?}");
    for (name, value) in [
        ("severity", "ERROR"),
        ("op", "route.unhandled"),
        ("path", PATH),
        ("method", "GET"),
        ("message", "database error: Panicked"),
    ] {
        assert_eq!(lines[0][name], value, "{name}");
    }
}

#[tokio::test]
async fn the_night_goes_on_when_the_caller_hangs_up() {
    let db = database("postgresql://nobody@127.0.0.1:9/none");
    let (start, started) = tokio::sync::oneshot::channel();
    let (go, gone) = tokio::sync::oneshot::channel::<()>();
    let (end, ended) = tokio::sync::oneshot::channel();
    let caller = tokio::spawn(async move {
        let night = async move {
            start.send(()).unwrap();
            gone.await.unwrap();
            end.send(()).unwrap();
            NightAnswer {
                status: StatusCode::OK,
                body: Value::Null,
            }
        };
        answer(&db, night).await.map(|_| ())
    });
    started.await.unwrap();
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    go.send(()).unwrap();
    ended.await.unwrap();
}

/// Stands for Next: keeps every page it is told to refresh.
async fn next() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let pages = Arc::new(Mutex::new(Vec::new()));
    let kept = pages.clone();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut got = Vec::new();
            let mut chunk = [0; 4096];
            let body = loop {
                let n = socket.read(&mut chunk).await.unwrap();
                assert_ne!(n, 0, "the call ended early");
                got.extend_from_slice(&chunk[..n]);
                let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                if let Ok(body) = serde_json::from_slice::<Value>(&got[at + 4..]) {
                    break body;
                }
            };
            for path in body["paths"].as_array().unwrap() {
                kept.lock().unwrap().push(path.as_str().unwrap().to_owned());
            }
            let ok = b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
            socket.write_all(ok).await.unwrap();
        }
    });
    (base, pages)
}

async fn insert(connection: &mut PgConnection, table: &str, rows: Vec<Value>) {
    let Some(Value::Object(first)) = rows.first() else {
        return;
    };
    let columns: Vec<String> = first.keys().map(|name| format!("\"{name}\"")).collect();
    let columns = columns.join(", ");
    let sql = format!(
        "insert into \"{table}\" ({columns}) select {columns} from jsonb_populate_recordset(null::\"{table}\", $1::text::jsonb)"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(Value::Array(rows).to_string())
        .execute(connection)
        .await
        .unwrap();
}

async fn seed(connection: &mut PgConnection, case: &Value) {
    sqlx::raw_sql(
        r#"truncate "Listing", "Seller", "Profile", "Category", "PartnerPurchaseLink" cascade"#,
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    let category =
        json!({ "id": "c1", "name": "x", "nameVi": "x", "slug": "x", "icon": "i", "color": "c" });
    insert(connection, "Category", vec![category]).await;
    let sellers = case["sellers"].as_array().unwrap().iter().map(|s| {
        json!({ "id": s[0], "name": s[1], "ownerId": null, "officialPartner": s[2].as_bool().unwrap_or(true) })
    });
    insert(connection, "Seller", sellers.collect()).await;
    let now = eno_db::DbTime::now().millis();
    let listings = case["rows"].as_array().unwrap().iter().map(|r| {
        let at = now - r[4].as_i64().unwrap() * 3_600_000;
        let at = time::OffsetDateTime::from_unix_timestamp(at / 1000).unwrap();
        let at = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            at.year(), u8::from(at.month()), at.day(), at.hour(), at.minute(), at.second()
        );
        json!({ "id": r[0], "sellerId": r[1], "externalId": r[2], "status": r[3], "price": 100, "condition": "used", "title": r[0],
            "description": "d", "location": "l", "city": "c", "images": "[]", "categoryId": "c1", "updatedAt": at })
    });
    insert(connection, "Listing", listings.collect()).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn nights_as_typescript() {
    let url = std::env::var("ENO_AFFILIATE_CRAWL_DB").expect("ENO_AFFILIATE_CRAWL_DB");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the fleet's database"
    );
    let db = database(&url);
    load_functions(&url).await;
    let mut connection = PgConnection::connect(&url).await.unwrap();
    let (base, pages) = next().await;
    let mut cases = 0;
    for case in recorded() {
        seed(&mut connection, &case).await;
        pages.lock().unwrap().clear();
        let cx = cx(db.clone(), &base, &case);
        let (status, body, _) = read(ask(&cx, Method::GET, &case).await).await;
        assert_eq!(u64::from(status), case["status"], "{case}");
        assert_eq!(body, case["body"].as_str().unwrap(), "{case}");
        let mut refreshed = pages.lock().unwrap().clone();
        refreshed.sort();
        refreshed.dedup();
        assert_eq!(json!(refreshed), case["pages"], "{case}");
        let left: Vec<(String, String)> =
            sqlx::query_as(r#"select id, status::text from "Listing" order by id"#)
                .fetch_all(&mut connection)
                .await
                .unwrap();
        assert_eq!(json!(left), case["left"], "{case}");
        cases += 1;
    }
    assert_eq!(cases, 177);
}
