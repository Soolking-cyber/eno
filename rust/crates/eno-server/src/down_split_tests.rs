#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::{Bytes, to_bytes},
    http::{StatusCode, header},
    middleware::from_fn_with_state,
    routing::any,
};
use eno_db::DbConfig;
use tower::ServiceExt;

use super::*;

/// Made here, so that no text in the repository has the shape of a key.
fn key() -> String {
    format!("Bearer eno_live_{}", "a1".repeat(16))
}

/// The two addresses give back the body that reached them. No database answers, so that every listing it is asked about is Next's.
fn routes() -> Router {
    let db = Db::open(&DbConfig::new("postgres://nobody@127.0.0.1:9/none").unwrap()).unwrap();
    let echo = || any(async |body: Bytes| body);
    let one = Router::new().route("/x/{id}", echo());
    let status = Router::new().route("/x/{id}/status", echo());
    one.route_layer(from_fn_with_state(db.clone(), removals))
        .merge(status.route_layer(from_fn_with_state(db, takedowns)))
}

/// `None`: nginx is told to ask Next. Otherwise the body that the route got.
async fn asked(method: &str, path: &str, keyed: bool, body: &str) -> Option<String> {
    let mut request = Request::builder().method(method).uri(path);
    if keyed {
        request = request.header(header::AUTHORIZATION, key());
    }
    let request = request.body(Body::from(body.to_owned())).unwrap();
    let answer = routes().oneshot(request).await.unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    if answer.headers().contains_key("x-accel-redirect") {
        return None;
    }
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    Some(String::from_utf8(body.to_vec()).unwrap())
}

#[test]
fn only_sold_and_hidden_take_a_listing_down() {
    for (body, down) in [
        (r#"{"status":"sold"}"#, true),
        (r#"{"status":"hidden","x":1}"#, true),
        (r#"{"status":"active"}"#, false),
        (r#"{"status":"Sold"}"#, false),
        (r#"{"status":["sold"]}"#, false),
        (r#"{"status":"sold","status":"active"}"#, false),
        (r#"["sold"]"#, false),
        ("{}", false),
        ("null", false),
        ("{status", false),
        ("", false),
    ] {
        assert_eq!(is_takedown(body.as_bytes()), down, "{body}");
    }
}

#[tokio::test]
async fn what_moves_before_a_key_is_counted() {
    let hide = r#"{"status":"hidden"}"#;
    let long = format!("{hide}{}", " ".repeat(64 * 1024));
    // Nobody's request is refused here, with its body.
    assert_eq!(
        asked("POST", "/x/l1/status", false, hide).await.as_deref(),
        Some(hide)
    );
    assert_eq!(
        asked("POST", "/x/l1/status", false, "{").await.as_deref(),
        Some("{")
    );
    assert_eq!(
        asked("DELETE", "/x/l1", false, "").await.as_deref(),
        Some("")
    );
    assert_eq!(asked("GET", "/x/l1", true, "").await.as_deref(), Some(""));
    // The database does not say whether it is a profile.
    assert_eq!(asked("POST", "/x/l1/status", true, hide).await, None);
    assert_eq!(asked("DELETE", "/x/l1", true, "").await, None);
    // An id that no listing can have asks no database.
    assert_eq!(
        asked("POST", "/x/l%00/status", true, hide).await.as_deref(),
        Some(hide)
    );
    assert_eq!(asked("POST", "/x/l%00/status", true, &long).await, None);
    assert_eq!(
        asked("POST", "/x/l%00/status", true, r#"{"status":"active"}"#).await,
        None
    );
}
