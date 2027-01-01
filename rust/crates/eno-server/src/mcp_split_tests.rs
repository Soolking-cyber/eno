#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::{Bytes, to_bytes},
    http::StatusCode,
    routing::any,
};
use tower::{Layer, ServiceExt};

use super::*;

/// Made here, so that no text in the repository has the shape of a key.
fn key() -> String {
    format!("Bearer eno_live_{}", "a1".repeat(16))
}

/// A route that gives back the body that reached it.
fn echo() -> Router {
    Router::new().fallback(any(async |body: Bytes| body))
}

fn mcp(keys: bool) -> Router {
    server(Server::SignedIn { at: At::Main, keys })
}

fn server(server: Server) -> Router {
    let layer = axum::middleware::from_fn_with_state(server, all_but_reads);
    Router::new().fallback_service(layer.layer(echo()))
}

/// Whether nginx is told to ask Next, and the answer's body.
async fn asked(
    router: Router,
    method: &str,
    credential: Option<&str>,
    body: &str,
) -> (bool, String) {
    let mut request = Request::builder().method(method).uri("/x");
    if let Some(credential) = credential {
        request = request.header(header::AUTHORIZATION, credential);
    }
    let request = request.body(Body::from(body.to_owned())).unwrap();
    let answer = router.oneshot(request).await.unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    let moved = answer.headers().get("x-accel-redirect").cloned();
    if let Some(to) = &moved {
        assert_eq!(to, "@eno_rs_to_next");
        assert_eq!(answer.headers().len(), 1, "{:?}", answer.headers());
    }
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    (moved.is_some(), String::from_utf8(body.to_vec()).unwrap())
}

fn call(name: &str) -> String {
    serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name } }).to_string()
}

#[tokio::test]
async fn which_calls_of_the_mcp_server_stay() {
    let key = key();
    let (nobody, keyed, token) = (None, Some(key.as_str()), Some("Bearer aaaa.bbbb"));
    let list = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#.to_owned();
    let both = |a: &str, b: &str| format!("[{},{}]", call(a), call(b));
    for (body, stranger, by_key) in [
        (list, false, false),
        (call("search_listings"), false, false),
        (call("search_docs"), true, true),
        (call("get_doc"), true, true),
        (call("get_shop"), false, false),
        (call("create_listing"), false, true),
        (call("send_message"), false, true),
        (call("get_conversation"), false, true),
        (call("promote_listing"), false, true),
        (call("no_such_tool"), false, true),
        (call(""), false, true),
        (both("get_shop", "list_webhooks"), false, false),
        (both("get_shop", "delete_listing"), false, true),
        (both("list_categories", "get_doc"), true, true),
        (
            r#"{"method":"tools/call","params":{"name":7}}"#.to_owned(),
            false,
            true,
        ),
        ("no json".to_owned(), true, true),
        ("[1e999]".to_owned(), true, true),
    ] {
        for (on, who, moved) in [
            (true, nobody, stranger),
            (false, nobody, stranger),
            (true, keyed, by_key),
            (false, keyed, true),
            (true, token, true),
        ] {
            let got = asked(mcp(on), "POST", who, &body).await;
            let kept = if moved { String::new() } else { body.clone() };
            assert_eq!(got, (moved, kept), "{body} keys={on} {}", who.is_some());
        }
    }
}

/// The address of the ChatGPT app is like the main one, the one of the ads has no docs tools, and the docs server looks at no credential.
#[tokio::test]
async fn which_calls_of_the_other_addresses_stay() {
    let key = key();
    let (keyed, token) = (Some(key.as_str()), Some("Bearer aaaa.bbbb"));
    let chatgpt = Server::SignedIn {
        at: At::Chatgpt,
        keys: true,
    };
    let ads = Server::SignedIn {
        at: At::Ads,
        keys: true,
    };
    let closed = Server::SignedIn {
        at: At::Ads,
        keys: false,
    };
    let long = format!("[\"{}\"]", "x".repeat(BODY_MAX));
    let list = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#.to_owned();
    for (body, moved) in [
        (list, [false; 5]),
        (call("search_docs"), [true, false, false, true, true]),
        (call("get_doc"), [true, false, false, true, true]),
        (call("get_shop"), [false, false, false, true, false]),
        (call("get_ad_offer"), [true, true, false, true, false]),
        (call("create_ad"), [true, true, false, true, false]),
        (call("list_ads"), [true, true, false, true, false]),
        (call("no_such_tool"), [true, true, false, true, false]),
        (long, [true; 5]),
        ("no json".to_owned(), [true; 5]),
    ] {
        for ((server_asked, who), moved) in [
            (chatgpt, keyed),
            (ads, keyed),
            (ads, None),
            (closed, keyed),
            (Server::Docs, token),
        ]
        .into_iter()
        .zip(moved)
        {
            // A key that is not answered here is handed on whatever it asks.
            let moved = moved || matches!(server_asked, Server::SignedIn { keys: false, .. });
            let got = asked(server(server_asked), "POST", who, &body).await.0;
            assert_eq!(
                got,
                moved,
                "{} {}",
                &body[..body.len().min(120)],
                who.is_some()
            );
        }
    }
    for at in [chatgpt, ads] {
        assert!(asked(server(at), "POST", token, &call("get_shop")).await.0);
    }
}

#[tokio::test]
async fn a_long_body_and_a_method_without_one() {
    let sized = |size: usize| format!("[\"{}\"]", "x".repeat(size - 4));
    assert!(!asked(mcp(true), "POST", None, &sized(BODY_MAX)).await.0);
    assert!(asked(mcp(true), "POST", None, &sized(BODY_MAX + 1)).await.0);
    for method in ["GET", "OPTIONS"] {
        assert!(
            !asked(mcp(false), method, Some("Bearer aaaa.bbbb"), "")
                .await
                .0
        );
    }
}
