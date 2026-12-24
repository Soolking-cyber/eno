#![allow(clippy::unwrap_used)]
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use eno_server::BUILD_SHA;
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
async fn internal_health_names_the_build() {
    let (status, cache, body) = get("/healthz").await;
    assert_eq!((status, cache.as_str()), (StatusCode::OK, "no-store"));
    assert_eq!(body, format!(r#"{{"ok":true,"sha":"{BUILD_SHA}"}}"#));
}

#[tokio::test]
async fn readiness_names_the_build_and_what_fails() {
    let (status, cache, body) = get("/readyz").await;
    assert_eq!((status, cache.as_str()), (StatusCode::OK, "no-store"));
    assert_eq!(
        body,
        format!(r#"{{"ok":true,"sha":"{BUILD_SHA}","failing":[]}}"#)
    );
}

#[tokio::test]
async fn public_health_does_not_name_the_build() {
    let (status, cache, body) = get("/api/rs/healthz").await;
    assert_eq!((status, cache.as_str()), (StatusCode::OK, "no-store"));
    assert_eq!(body, r#"{"ok":true}"#);
}

#[tokio::test]
async fn unknown_path_is_an_uncached_empty_404() {
    let (status, cache, body) = get("/api/anything").await;
    assert_eq!(
        (status, cache.as_str(), body.as_str()),
        (StatusCode::NOT_FOUND, "no-store", "")
    );
}
