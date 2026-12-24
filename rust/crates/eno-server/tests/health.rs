#![allow(clippy::unwrap_used)]
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use tower::ServiceExt;

async fn get(path: &str) -> (StatusCode, String, String) {
    let res = eno_server::app()
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let cache = res.headers()["cache-control"].to_str().unwrap().to_owned();
    let body = to_bytes(res.into_body(), 4096).await.unwrap();
    (status, cache, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn health_answers_on_both_paths() {
    for path in ["/healthz", "/api/rs/healthz"] {
        let (status, cache, body) = get(path).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(cache, "no-store");
        assert_eq!(body, r#"{"ok":true,"sha":"dev"}"#);
    }
}

#[tokio::test]
async fn unknown_path_is_an_uncached_empty_404() {
    let (status, cache, body) = get("/api/anything").await;
    assert_eq!(
        (status, cache.as_str(), body.as_str()),
        (StatusCode::NOT_FOUND, "no-store", "")
    );
}
