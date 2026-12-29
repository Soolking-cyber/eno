#![allow(clippy::unwrap_used)]

use axum::{
    Router,
    body::{Bytes, to_bytes},
    http::StatusCode,
    middleware::from_fn,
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
    let moved = answer.headers().get(ACCEL).cloned();
    if let Some(to) = &moved {
        assert_eq!(to, "@eno_rs_to_next");
        assert_eq!(answer.headers().len(), 1, "{:?}", answer.headers());
    }
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    (moved.is_some(), String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn who_is_answered_here_by_the_partner_api() {
    let api = || Router::new().fallback_service(from_fn(all_but_keys).layer(echo()));
    let (good, lower) = (key(), key().replace("Bearer", "bearer"));
    for (credential, moved) in [
        (None, false),
        (Some(good.as_str()), false),
        (Some(lower.as_str()), false),
        (Some("Bearer aaaa.bbbb"), true),
        (Some("Bearer eno_live_short"), true),
        (Some("Basic YTpi"), true),
        (Some(""), true),
    ] {
        assert_eq!(
            asked(api(), "GET", credential, "").await.0,
            moved,
            "{credential:?}"
        );
    }
}
