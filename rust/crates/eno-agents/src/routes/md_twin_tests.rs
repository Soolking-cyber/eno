//! Against a throwaway database with `scripts/rust-login-reads.sql` applied, and a stand-in for Next. The expected answers are the
//! TypeScript route's on the same rows (`w/md-pages/oracle/db.ts`).
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::{DbConfig, RoleCheck};
use serde_json::Value;
use tokio::net::TcpListener;
use tower::ServiceExt;

use super::*;

const RECORDED: &str = include_str!("../../tests/fixtures/md-pages-db.jsonl");
const SEED: &str = include_str!("../../tests/fixtures/md-pages-seed.sql");

type Asked = Arc<Mutex<Vec<(String, HeaderMap)>>>;

/// The pages the stand-in of the recording has.
async fn stand_in(asked: Asked, request: Request) -> axum::response::Response {
    let path = request.uri().path().trim_start_matches('/').to_owned();
    asked
        .lock()
        .unwrap()
        .push((path.clone(), request.headers().clone()));
    let page = |title: &str| {
        format!(
            "<!DOCTYPE html><html><head><title>x</title></head><body><nav>n</nav><main><h1>{title}</h1><p>Text of {title}, with <a href=\"/about\">a link</a>.</p></main></body></html>"
        )
    };
    let html = [("content-type", "text/html; charset=utf-8")];
    match path.as_str() {
        "contact" => (html, "<main><p>none</p></main>".to_owned()).into_response(),
        "terms" => (StatusCode::FOUND, [("location", "/about")]).into_response(),
        "privacy" => ([("content-type", "application/json")], "{}").into_response(),
        "safety" => (StatusCode::INTERNAL_SERVER_ERROR, html, page("err")).into_response(),
        _ => (html, page(&path)).into_response(),
    }
}

/// The TypeScript route throws where the page began and broke off, so that is no "not found"; an answer that is no page still is nothing.
#[tokio::test]
async fn a_page_that_breaks_off_is_an_error_and_not_a_missing_page() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let next = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut asked = [0; 4096];
            let n = socket.read(&mut asked).await.unwrap();
            let said: &[u8] = match asked[..n].starts_with(b"GET /whole") {
                true => b"HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: 13\r\nconnection: close\r\n\r\n<main></main>",
                false if asked[..n].starts_with(b"GET /broken") => {
                    b"HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: 500\r\nconnection: close\r\n\r\n<main>"
                }
                false => b"HTTP/1.1 404 Not Found\r\ncontent-type: text/html\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            };
            socket.write_all(said).await.unwrap();
        }
    });
    let fetch = Fetch::inside(HangUp::Fails, &[&next]).unwrap();
    let ask = async |path: &str| page_html(&fetch, &next, "https://eno.vn", path).await;
    assert_eq!(ask("whole").await, Some(Ok("<main></main>".to_owned())));
    assert_eq!(ask("broken").await, Some(Err(())));
    assert_eq!(ask("missing").await, None);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_twin_as_typescript_on_the_same_rows() {
    let url = std::env::var("MD_TWIN_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "{url}"
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let next = format!("http://{}/", listener.local_addr().unwrap());
    let asked: Asked = Arc::default();
    let kept = asked.clone();
    let app = axum::Router::new().fallback(move |request: Request| stand_in(kept.clone(), request));
    tokio::spawn(async move { axum::serve(listener, app).await });

    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = <sqlx::PgConnection as sqlx::Connection>::connect(&url)
        .await
        .unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(SEED.to_owned()))
        .execute(&mut admin)
        .await
        .unwrap();
    let edition = EditionConfig::from_env(|key| match key {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.com".to_owned()),
        _ => None,
    })
    .unwrap();
    let scope = EditionScope::new(db.clone(), &edition);
    let cx = Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(Vec::<(String, String)>::new())),
    };
    let routes = group(&next, scope, "https://eno.vn")
        .unwrap()
        .with_state(cx);
    let ask = async |p: Option<&str>, ip: &str| {
        let query = p.map_or_else(String::new, |p| {
            format!("?p={}", js_compat::url::encode_component(p))
        });
        let mut request = Request::get(format!("/md/twin{query}"))
            .header("cookie", "a=1")
            .body(Body::empty())
            .unwrap();
        request.extensions_mut().insert(ClientIp(ip.into()));
        routes.clone().oneshot(request).await.unwrap()
    };
    let mut seen = 0;
    for (at, line) in RECORDED.lines().enumerate() {
        let want: Value = serde_json::from_str(line).unwrap();
        let p = want["p"].as_str();
        let (ip, times) = match want["after"].as_u64() {
            Some(before) => ("203.0.113.9".to_owned(), before),
            None => (format!("198.51.100.{}", at + 1), 0),
        };
        for _ in 0..times {
            ask(p, &ip).await;
        }
        let response = ask(p, &ip).await;
        assert_eq!(
            u64::from(response.status().as_u16()),
            want["status"].as_u64().unwrap(),
            "{line}"
        );
        for (name, value) in want["headers"].as_object().unwrap() {
            let got = response.headers().get(name).map(|v| v.to_str().unwrap());
            assert_eq!(got, value.as_str(), "{name} {line}");
        }
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            std::str::from_utf8(&body).unwrap(),
            want["body"].as_str().unwrap(),
            "{line}"
        );
        seen += 1;
    }
    assert!(seen > 50, "{seen}");
    let asked = asked.lock().unwrap();
    let (_, headers) = &asked[0];
    assert_eq!(headers["host"], "eno.vn");
    assert_eq!(headers["accept"], "text/html");
    assert_eq!(headers["accept-language"], "en");
    assert!(!headers.contains_key("cookie"));
}
