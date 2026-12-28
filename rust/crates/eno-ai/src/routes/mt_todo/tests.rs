//! Both routes. Expected answers are what the TypeScript routes gave (`oracle/routes.ts`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::handler::Handler;
use axum::http::{HeaderValue, Method, Request};
use axum::routing::{MethodRouter, any_service};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{
    Db, DbConfig, RoleCheck,
    sqlx::{self, Connection, PgConnection},
};
use eno_fetch::Fetch;
use serde_json::{Value, json};

use super::super::mt_rows;
use super::*;

const PURGE_SECRET: &str = "0123456789abcdef0123456789abcdef";

/// The two routers over one job, as the service mounts them.
struct Site {
    todo: MethodRouter,
    rows: MethodRouter,
}

fn site(db: &Db, bridge: &str, token: Option<&str>) -> Site {
    let mut values = vec![
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@x.example"),
    ];
    values.extend(token.map(|t| ("MT_JOB_TOKEN", t)));
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(bridge, PURGE_SECRET).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            values
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v.to_owned())),
        )),
    };
    let kept = Kept::default();
    Site {
        todo: any_service(super::router(kept.clone()).with_state(cx.clone())),
        rows: any_service(mt_rows::router(kept).with_state(cx)),
    }
}

/// A pool that never connects: for requests that stop before the database.
fn no_db() -> Db {
    Db::open(&DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap()).unwrap()
}

fn padded(bytes: usize) -> String {
    format!(r#"{{"rows":[],"p":"{}"}}"#, "a".repeat(bytes - 17))
}

/// The request of a recorded case, with headers as the server's parser leaves them: each letter one byte, no spaces at the ends.
fn request(case: &Value) -> Request<Body> {
    let method = case["m"].as_str().unwrap();
    let path = if method == "GET" { "todo" } else { "rows" };
    let mut request = Request::builder()
        .method(method)
        .uri(format!("/api/mt/{path}"));
    for auth in case["auth"].as_array().into_iter().flatten() {
        let bytes: Vec<u8> = auth
            .as_str()
            .unwrap()
            .trim_matches([' ', '\t'])
            .chars()
            .map(|c| u8::try_from(c).unwrap())
            .collect();
        request = request.header("authorization", HeaderValue::from_bytes(&bytes).unwrap());
    }
    if let Some(length) = case["declared"].as_u64() {
        request = request.header("content-length", length);
    }
    let body = match (case["pad"].as_u64(), case["body"].as_str()) {
        (Some(n), _) => Body::from(padded(n as usize)),
        (None, Some(body)) => Body::from(body.to_owned()),
        (None, None) => Body::empty(),
    };
    request.body(body).unwrap()
}

async fn send(site: &Site, request: Request<Body>) -> Response {
    let router = if request.uri().path().ends_with("todo") {
        &site.todo
    } else {
        &site.rows
    };
    Handler::call(router.clone(), request, ()).await
}

async fn answered(response: Response) -> (u16, Option<String>, Option<String>, String) {
    let status = response.status().as_u16();
    let of = |name| {
        response
            .headers()
            .get(name)
            .map(|v| v.to_str().unwrap().to_owned())
    };
    let (cache, kind) = (of(header::CACHE_CONTROL), of(header::CONTENT_TYPE));
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        cache,
        kind,
        String::from_utf8(body.to_vec()).unwrap(),
    )
}

fn expected(case: &Value) -> (u16, Option<String>, Option<String>, String) {
    let text = |key: &str| case[key].as_str().map(str::to_owned);
    (
        u16::try_from(case["status"].as_u64().unwrap()).unwrap(),
        text("cache"),
        text("type"),
        text("out").unwrap(),
    )
}

#[tokio::test]
async fn refusals_as_typescript() {
    let db = no_db();
    let mut n = 0;
    for line in include_str!("../../../tests/fixtures/mt-routes.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let site = site(&db, "http://127.0.0.1:9", case["token"].as_str());
        let got = answered(send(&site, request(&case)).await).await;
        assert_eq!(got, expected(&case), "{line:.200}");
        n += 1;
    }
    assert!(n >= 50, "{n}");
}

#[tokio::test]
async fn other_methods_and_what_is_read_differently() {
    let db = no_db();
    let token = "t".repeat(40);
    let site = site(&db, "http://127.0.0.1:9", Some(&token));
    let ask = |method: Method, path: &str, body: &str| {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", format!("Bearer {token}"))
            .body(Body::from(body.to_owned()))
            .unwrap();
        send(&site, request)
    };
    let options = ask(Method::OPTIONS, "/api/mt/rows", "").await;
    assert_eq!(options.status(), 204);
    assert_eq!(options.headers()[header::ALLOW], "OPTIONS, POST");
    assert_eq!(ask(Method::GET, "/api/mt/rows", "").await.status(), 405);
    assert_eq!(ask(Method::POST, "/api/mt/todo", "").await.status(), 405);
    // JavaScript reads these two and would answer 200: a deliberate difference.
    let deep = format!(
        r#"{{"rows":[],"p":{}{}}}"#,
        "[".repeat(200),
        "]".repeat(200)
    );
    for body in [r#"{"rows":[],"x":1e400}"#, deep.as_str()] {
        let (status, _, _, out) = answered(ask(Method::POST, "/api/mt/rows", body).await).await;
        assert_eq!((status, out.as_str()), (400, r#"{"error":"bad_request"}"#));
    }
    // HEAD runs GET, whose work fails here for want of a database: an empty 500.
    let (status, cache, _, out) = answered(ask(Method::GET, "/api/mt/todo", "").await).await;
    assert_eq!((status, cache, out), (500, None, String::new()));
}

/// Next's purge address on this machine.
async fn next() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let router = axum::Router::new().fallback(async || "");
    tokio::spawn(async move { axum::serve(listener, router).await });
    base
}

/// The answer with its hand-written refusals in one order: TypeScript reads those rows in no order, Rust by id.
fn settled(mut answer: (u16, Option<String>, Option<String>, String)) -> Value {
    // Half of an emoji echoed back: TypeScript writes its escape, Rust U+FFFD (a listed difference), and this reader mends it.
    let mut body = js_compat::json::parse(&answer.3).unwrap();
    if let Some(all) = body.get_mut("rejected").and_then(Value::as_array_mut) {
        let first = all
            .iter()
            .position(|r| r["why"] == "a hand-written translation is kept")
            .unwrap_or(all.len());
        all[first..].sort_by_key(Value::to_string);
        answer.3 = body.to_string();
    }
    json!([answer.0, answer.1, answer.2, answer.3])
}

/// `MT_JOB_DB="$(fleetdb area-mt-1)"`; the tables it uses are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_database_steps_as_typescript() {
    let url = std::env::var("MT_JOB_DB").expect("MT_JOB_DB");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let db = Db::connect(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off))
        .await
        .unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut run = async |sql: &str| {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut admin)
            .await
            .unwrap();
    };
    let (token, bridge) = ("t".repeat(40), next().await);
    let fresh = || site(&db, &bridge, Some(&token));
    let mut now = fresh();
    // The setup statements are area-mt-2's; the requests and answers are this unit's recording, in the same order.
    let recorded: Vec<Value> = include_str!("../../../tests/fixtures/mt-routes-db.jsonl")
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .filter(|c: &Value| c["m"].is_string())
        .collect();
    let mut recorded = recorded.iter();
    let mut compared = 0;
    let mut same = async |site: &Site, case: &Value| {
        let got = answered(send(site, request(case)).await).await;
        assert_eq!(settled(got), settled(expected(case)), "request {compared}");
        compared += 1;
    };
    let steps = include_str!("../../../tests/fixtures/mt-job-db.jsonl");
    for line in steps.lines().filter(|l| !l.is_empty()) {
        let step: Value = serde_json::from_str(line).unwrap();
        if let Some(sql) = step["sql"].as_str() {
            run(sql).await;
        } else if step["age"].is_number() {
            // A new job has no snapshot: what an old one does for a text it does not know.
            now = fresh();
        } else {
            same(&now, recorded.next().unwrap()).await;
        }
    }
    let mut rest: Vec<&Value> = recorded.collect();
    let broken = rest.pop().unwrap();
    for case in rest {
        same(&now, case).await;
    }
    run(r#"ALTER TABLE "Listing" RENAME TO "Listing_away""#).await;
    same(&fresh(), broken).await;
    run(r#"ALTER TABLE "Listing_away" RENAME TO "Listing""#).await;
    assert_eq!(compared, 15);
}
