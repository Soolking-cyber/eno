//! Expected values from `oracle/route.ts`: the TypeScript route with the real `book.ts` over Prisma on a throwaway database. The chain and
//! the facilitator are a server on this machine that gives the recorded answers in their order.
//!
//! The ignored ones: `ENO_CRON_ADS_RECONCILE_DB="$(fleetdb area-cron-ads-reconcile-1)"`, which is emptied.
//! `ENO_CRON_ADS_RECONCILE_FULL` names the full recording, unpacked.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::digest::{SHA256, digest};
use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::response::Response;
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{self, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::json;
use serde_json::json;

use super::*;
use crate::x402_config::testing::Server;

const SECRET: &str = "Bearer cron-secret";

/// The first line of the recording (answers, SQL, settings), then the cases.
fn recording() -> (Value, Vec<Value>) {
    let text = match std::env::var("ENO_CRON_ADS_RECONCILE_FULL") {
        Ok(path) => format!("[]\n{}", std::fs::read_to_string(path).unwrap()),
        Err(_) => concat!(
            include_str!("../../tests/fixtures/area-cron-ads-reconcile-1.jsonl"),
            include_str!("../../tests/fixtures/area-cron-ads-reconcile-1-2.jsonl")
        )
        .to_owned(),
    };
    let (long, rest) = text.split_once('\n').unwrap();
    // `‹n›` stands for a text of the first line. The last one was put in last.
    let long: Vec<String> = serde_json::from_str(long).unwrap();
    let whole = |line: &str| {
        let long = long.iter().enumerate().rev();
        let line = long.fold(line.to_owned(), |line, (i, long)| {
            line.replace(&format!("‹{i}›"), long)
        });
        json::parse(&line).unwrap_or_else(|e| panic!("{e}: {line}"))
    };
    let mut lines = rest.lines().map(whole);
    let head = lines.next().unwrap();
    (head, lines.collect())
}

fn database(url: &str) -> Db {
    Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

/// The recording's settings, changed by those of the case, with `at` for the address of the stand-in server.
fn cx(db: Db, fetch: Fetch, at: &str, head: &Value, case: &Value) -> Cx {
    let mut env = head["env"].as_object().unwrap().clone();
    for (name, value) in case["env"].as_object().into_iter().flatten() {
        env.insert(name.clone(), value.clone());
    }
    let env = env.iter().filter_map(|(name, value)| {
        let value = value.as_str()?.replace("{at}", &format!("http://{at}"));
        Some((name.clone(), value))
    });
    Cx {
        db,
        fetch,
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(env)),
    }
}

/// No database and no services.
fn nowhere(head: &Value, case: &Value) -> Cx {
    let db = database("postgresql://nobody@127.0.0.1:9/none");
    cx(db, Fetch::public().unwrap(), "127.0.0.1:9", head, case)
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

async fn read(response: Response) -> (u16, String) {
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn answers_as_recorded(cx: &Cx, case: &Value) {
    let response = ask(
        cx,
        Method::GET,
        case["query"].as_str(),
        case["header"].as_str(),
    )
    .await;
    // Next sends the type alone; `eno_guard` adds the charset for every route.
    let kind = response.headers()[header::CONTENT_TYPE].to_str().unwrap();
    assert!(kind.starts_with("application/json"), "{case} {kind}");
    let (status, body) = read(response).await;
    assert_eq!(
        json!([status, body]),
        json!([case["status"], case["body"]]),
        "{case}"
    );
}

/// Whether the recorded answer was given before the first look into the database.
fn without_database(case: &Value) -> bool {
    let (status, body) = (case["status"].as_u64().unwrap(), &case["body"]);
    let bad_address = status == 500 && case["env"]["X402_FACILITATOR_URL"].is_string();
    [400, 401].contains(&status) || body == r#"{"on":false}"# || bad_address
}

#[tokio::test]
async fn refusals_and_no_sale_as_typescript() {
    let (head, cases) = recording();
    let mut played = 0;
    for case in cases.iter().filter(|case| without_database(case)) {
        answers_as_recorded(&nowhere(&head, case), case).await;
        played += 1;
    }
    assert!(played > 75, "{played}");
}

#[test]
fn a_dry_run_is_asked_as_typescript_reads_it() {
    let (_, cases) = recording();
    let mut played = 0;
    for case in cases.iter().filter(|case| case["header"] == SECRET) {
        let Some(query) = case["query"].as_str() else {
            continue;
        };
        assert_eq!(asks_for_dry_run(query), case["status"] == 400, "{query}");
        played += 1;
    }
    assert!(played > 30, "{played}");
}

#[tokio::test]
async fn only_a_get_with_the_secret_runs() {
    // Nothing for sale: a run would answer 200.
    let cx = nowhere(
        &recording().0,
        &json!({ "env": { "X402_PAY_TO": Value::Null } }),
    );
    let (status, body) = read(ask(&cx, Method::GET, None, Some(SECRET)).await).await;
    assert_eq!((status, body.as_str()), (200, r#"{"on":false}"#));
    for method in [
        Method::HEAD,
        Method::POST,
        Method::PUT,
        Method::PATCH,
        Method::DELETE,
    ] {
        let (status, body) = read(ask(&cx, method, None, Some(SECRET)).await).await;
        assert_eq!((status, body.as_str()), (405, ""));
    }
    let options = ask(&cx, Method::OPTIONS, None, None).await;
    assert_eq!(options.status(), 204);
    assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");
}

#[tokio::test]
async fn a_database_that_is_not_there_is_a_500() {
    let cx = nowhere(&recording().0, &Value::Null);
    let (status, body) = read(ask(&cx, Method::GET, None, Some(SECRET)).await).await;
    assert_eq!(
        (status, body.as_str()),
        (500, r#"{"error":"internal_error"}"#)
    );
}

/// The line goes to the stderr of the process, so the test starts itself again and reads it there.
#[tokio::test]
async fn an_error_is_logged_when_the_caller_has_left() {
    const NAME: &str =
        "routes::cron_ads_reconcile::tests::an_error_is_logged_when_the_caller_has_left";
    const CHILD: &str = "ENO_CRON_CALLER_LEFT";
    if std::env::var_os(CHILD).is_none() {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([NAME, "--exact"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&child.stdout);
        let log = String::from_utf8_lossy(&child.stderr);
        assert!(said.contains("1 passed"), "{said}{log}");
        let lines: Vec<Value> = log
            .lines()
            .filter(|line| line.contains("route.unhandled"))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 1, "{log}");
        assert_eq!([&lines[0]["path"], &lines[0]["method"]], [PATH, "GET"]);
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
    let db = database(&format!("postgresql://postgres@{address}/none"));
    let fetch = Fetch::public().unwrap();
    let cx = cx(db, fetch, "127.0.0.1:9", &recording().0, &Value::Null);
    let call = ask(&cx, Method::GET, None, Some(SECRET));
    let answer = tokio::time::timeout(Duration::from_millis(300), call).await;
    assert!(answer.is_err());
    left.send(()).unwrap();
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
}

fn own_url() -> String {
    let url = std::env::var("ENO_CRON_ADS_RECONCILE_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

/// The login of the route.
fn app_url() -> String {
    let own = own_url();
    let Ok(url) = std::env::var("ENO_CRON_ADS_RECONCILE_APP_DB") else {
        return own;
    };
    let place = |url: &str| url.split_once('@').unwrap().1.to_owned();
    assert_eq!(place(&url), place(&own), "another database");
    url
}

async fn run(own: &mut PgConnection, sql: &str) {
    let sql = sqlx::AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(own).await.unwrap();
}

/// A connection for `TRUNCATE` and triggers. One test at a time: the lock goes with the connection.
async fn own_connection(head: &Value) -> PgConnection {
    let mut own = PgConnection::connect(&own_url()).await.unwrap();
    run(&mut own, "SELECT pg_advisory_lock(1)").await;
    for sql in head["seed"].as_array().unwrap() {
        run(&mut own, sql.as_str().unwrap()).await;
    }
    // It plays somebody else who deletes a row; the login of the service may not.
    run(&mut own, "ALTER FUNCTION t_changed() SECURITY DEFINER").await;
    own
}

/// The rows of the case and nothing else.
async fn fill(own: &mut PgConnection, head: &Value, case: &Value) {
    for sql in head["reset"].as_array().unwrap() {
        run(own, sql.as_str().unwrap()).await;
    }
    let insert = sqlx::AssertSqlSafe(head["insert"].as_str().unwrap().to_owned());
    let insert = sqlx::query(insert).bind(&case["rows"]);
    insert.execute(own).await.unwrap();
}

async fn left(own: &mut PgConnection, head: &Value) -> Value {
    let sql = sqlx::AssertSqlSafe(head["left"].as_str().unwrap().to_owned());
    let rows: Vec<String> = sqlx::query_scalar(sql).fetch_all(own).await.unwrap();
    rows.iter().map(|row| json::parse(row).unwrap()).collect()
}

fn answers(head: &Value, case: &Value) -> Vec<(u64, String)> {
    let answer = |name: &Value| {
        let answer = &head["answers"][name.as_str().unwrap()];
        let body = answer[1].as_str().unwrap().to_owned();
        (answer[0].as_u64().unwrap(), body)
    };
    case["http"]
        .as_array()
        .unwrap()
        .iter()
        .map(answer)
        .collect()
}

/// A question as the recording names it: the method on the chain, or a settlement with the hash of its body.
fn told((head, body): &(String, String)) -> String {
    let path = head.split(' ').nth(1).unwrap();
    if path == "/f/settle" {
        let hash = digest(&SHA256, body.as_bytes());
        let hex: String = hash.as_ref()[..4]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        return format!("s {hex}");
    }
    assert_eq!(path, "/rpc");
    let method = json::parse(body).unwrap()["method"].clone();
    let short = match method.as_str().unwrap() {
        "eth_blockNumber" => "b",
        "eth_getLogs" => "l",
        "eth_getTransactionReceipt" => "r",
        "eth_call" => "c",
        other => other,
    };
    short.to_owned()
}

/// Status, body, the questions to the chain and the facilitator, and the rows left are those of the TypeScript.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_run_is_that_of_typescript() {
    let (head, cases) = recording();
    let mut own = own_connection(&head).await;
    let server = Server::start();
    let db = database(&app_url());
    for case in &cases {
        fill(&mut own, &head, case).await;
        let without = case["without"].as_str().map(|what| &head["without"][what]);
        let missing = without.is_some();
        if let Some(without) = without {
            run(&mut own, without[0].as_str().unwrap()).await;
        }
        server.give(answers(&head, case));
        // A table that changed its columns: no connection may know the old ones.
        let db = if missing {
            database(&app_url())
        } else {
            db.clone()
        };
        let cx = cx(db, server.http.clone(), &server.at, &head, case);
        answers_as_recorded(&cx, case).await;
        if let Some(without) = without {
            run(&mut own, without[1].as_str().unwrap()).await;
        }
        let asked: Vec<String> = server.asked().iter().map(told).collect();
        assert_eq!(json!(asked), case["asked"], "{case}");
        assert_eq!(left(&mut own, &head).await, case["left"], "{case}");
    }
    assert!(cases.len() > 248, "{}", cases.len());
}

/// Only in Rust: the timer's caller gives up while a row waits. The sweep goes on to the end.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_caller_who_leaves_does_not_stop_the_sweep() {
    let (head, _) = recording();
    let mut own = own_connection(&head).await;
    let rows = json!({
        "rows": [
            ["a", "unknown", 3000, 3000, -2700, "l1", "http", "s1"],
            ["b", "unknown", 2000, 3000, -2700, "l1", "http", "s1"],
        ],
        "http": ["block", "none", "none", "no", "block", "none", "none", "no"],
    });
    fill(&mut own, &head, &rows).await;
    let server = Server::start();
    server.give(answers(&head, &rows));
    let db = database(&app_url());
    let cx = cx(db, server.http.clone(), &server.at, &head, &rows);
    let mut other = PgConnection::connect(&own_url()).await.unwrap();
    run(
        &mut other,
        r#"BEGIN; SELECT 1 FROM "ListingAd" WHERE id = 'a' FOR UPDATE"#,
    )
    .await;
    let call = ask(&cx, Method::GET, None, Some(SECRET));
    let answer = tokio::time::timeout(Duration::from_millis(800), call).await;
    assert!(answer.is_err());
    let statuses = r#"SELECT status FROM "ListingAd" ORDER BY id"#;
    let now: Vec<String> = sqlx::query_scalar(statuses)
        .fetch_all(&mut own)
        .await
        .unwrap();
    assert_eq!(now, ["unknown", "unknown"]);
    run(&mut other, "COMMIT").await;
    // `shutdown` would end the sweep between two rows, so wait for the second one first.
    for _ in 0..100 {
        let now: Vec<String> = sqlx::query_scalar(statuses)
            .fetch_all(&mut own)
            .await
            .unwrap();
        if now == ["failed", "failed"] {
            assert!(cx.db.shutdown(Duration::from_secs(5)).await);
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the sweep stopped with its caller");
}
