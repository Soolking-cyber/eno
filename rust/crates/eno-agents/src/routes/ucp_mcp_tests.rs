//! Against `oracle/mcp.ts`: every message that runs no operation.
#![allow(clippy::unwrap_used)]

use axum::http::{HeaderValue, Request};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

use super::*;
use crate::ucp_http::tests::{assert_answer, bytes, catalog, cx, rows, sql, throwaway};

async fn post_to(cx: &Cx, version: Option<&Value>, body: Body) -> Response {
    let mut request = Request::post("/api/ucp/mcp");
    if let Some(version) = version {
        let version = bytes(version);
        let version = HeaderValue::from_bytes(version.trim_ascii()).unwrap();
        request = request.header("mcp-protocol-version", version);
    }
    let router = routes(catalog(cx))
        .layer(Extension(ClientIp("off-edge".into())))
        .with_state(cx.clone());
    let answer = router.oneshot(request.body(body).unwrap()).await;
    answer.unwrap()
}

#[tokio::test]
async fn messages_as_typescript() {
    let cx = cx("postgres://nobody@127.0.0.1:9/none");
    let catalog = catalog(&cx);
    let recorded = rows(include_str!("../../tests/fixtures/ucp-mcp-messages.jsonl"));
    let common = &recorded[0]["common"];
    assert_answer(get().await, &recorded[0]["get"], &Value::Null, "GET").await;
    assert_answer(
        options().await,
        &recorded[0]["options"],
        &Value::Null,
        "OPTIONS",
    )
    .await;
    let mut seen = 0;
    for row in &recorded[1..] {
        let Some(text) = row["text"]
            .as_str()
            .filter(|_| row.get("version").is_none())
        else {
            continue;
        };
        // The route's decoder drops one byte-order mark.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let got = respond(cx.clone(), Arc::clone(&catalog), "off-edge", text).await;
        let got = match row["sha"].as_str() {
            None => got,
            Some(sha) => {
                let (head, body) = got.into_parts();
                let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
                let hex: String = Sha256::digest(&body)
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                assert_eq!(hex, sha, "{text}");
                Response::from_parts(head, Body::empty())
            }
        };
        assert_answer(got, &row["res"], common, text).await;
        seen += 1;
    }
    assert!(seen > 75, "{seen}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn versions_sizes_and_the_limiter_as_typescript() {
    let cx = throwaway();
    let recorded = rows(include_str!("../../tests/fixtures/ucp-mcp-messages.jsonl"));
    let common = &recorded[0]["common"];
    let mut seen = 0;
    for row in &recorded[1..] {
        if row.get("version").is_none() && row.get("len").is_none() {
            continue;
        }
        let body = if row["text"].is_string() {
            row["text"].clone()
        } else {
            row.clone()
        };
        let got = post_to(&cx, row.get("version"), Body::from(bytes(&body))).await;
        assert_answer(got, &row["res"], common, &row.to_string()).await;
        seen += 1;
    }
    assert_eq!(seen, 11);
    sql(&cx, "TRUNCATE rl_window").await;
    let spend = "SELECT rl_check('ucp-mcp-ip', 'off-edge', 600, 60) FROM generate_series(1, 600)";
    sql(&cx, spend).await;
    let got = post_to(&cx, None, Body::from("{")).await;
    let wait = got.headers()[header::RETRY_AFTER]
        .to_str()
        .unwrap()
        .to_owned();
    let body = format!(
        r#"{{"jsonrpc":"2.0","id":null,"error":{{"code":-32000,"message":"Rate limit exceeded","data":{{"code":"rate_limited","retry_after":{wait}}}}}}}"#
    );
    let headers = serde_json::json!({ "retry-after": "{sec}", "cache-control": "no-store", "content-type": "application/json;charset=utf-8" });
    let wanted = serde_json::json!({ "status": 429, "headers": headers, "body": body });
    assert_answer(got, &wanted, common, "limited").await;
    sql(&cx, "TRUNCATE rl_window").await;
}
