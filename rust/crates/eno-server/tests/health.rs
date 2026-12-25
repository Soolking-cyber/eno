#![allow(clippy::unwrap_used)]
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use eno_guard::Guard;
use eno_server::{BUILD_SHA, app, database, settings};
use tower::ServiceExt;

const SECRET: &str = "s3cret";

fn guard() -> Guard {
    let env = |name: &str| match name {
        "EDGE_SECRET" => Some(SECRET.to_owned()),
        "NEXT_PUBLIC_APP_REVIEW_GATES" => Some(String::new()),
        _ => None,
    };
    Guard::new(settings(env).unwrap()).unwrap()
}

async fn get(path: &str, secret: Option<&str>) -> (StatusCode, String, String) {
    let mut request = Request::get(path).header("host", "eno.vn");
    if let Some(secret) = secret {
        request = request.header("x-eno-edge", secret);
    }
    let res = app(guard(), None)
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let cache = res.headers().get("cache-control");
    let cache = cache
        .map(|v| v.to_str().unwrap().to_owned())
        .unwrap_or_default();
    let body = to_bytes(res.into_body(), 4096).await.unwrap();
    (status, cache, String::from_utf8(body.to_vec()).unwrap())
}

fn no_store(status: StatusCode, body: &str) -> (StatusCode, String, String) {
    (status, "no-store".to_owned(), body.to_owned())
}

#[tokio::test]
async fn internal_health_names_the_build_and_needs_no_secret() {
    let healthy = format!(r#"{{"ok":true,"sha":"{BUILD_SHA}"}}"#);
    let ready = format!(r#"{{"ok":true,"sha":"{BUILD_SHA}","failing":[]}}"#);
    assert_eq!(
        get("/healthz", None).await,
        no_store(StatusCode::OK, &healthy)
    );
    assert_eq!(get("/readyz", None).await, no_store(StatusCode::OK, &ready));
}

#[tokio::test]
async fn public_health_is_behind_the_guard_and_does_not_name_the_build() {
    let open = no_store(StatusCode::OK, r#"{"ok":true}"#);
    assert_eq!(get("/api/rs/healthz", Some(SECRET)).await, open);
    for secret in [None, Some("wrong"), Some("")] {
        let refused = (StatusCode::FORBIDDEN, String::new(), "Forbidden".to_owned());
        assert_eq!(get("/api/rs/healthz", secret).await, refused);
    }
}

#[tokio::test]
async fn what_is_not_served_here_is_an_uncached_empty_404() {
    // The last one is /healthz once it is clean, and must not reach the route in front of the guard.
    for path in [
        "/api/anything",
        "/",
        "/c/rentals",
        "/robots.txt",
        "/api/%2e%2e/healthz",
    ] {
        let answer = get(path, Some(SECRET)).await;
        assert_eq!(answer, no_store(StatusCode::NOT_FOUND, ""), "{path}");
    }
}

#[test]
fn the_server_does_not_start_without_the_edge_secret_or_the_list_of_gates() {
    assert!(settings(|_| Some("x".to_owned())).is_ok());
    assert!(settings(|_| Some(String::new())).is_err());
    for missing in ["EDGE_SECRET", "NEXT_PUBLIC_APP_REVIEW_GATES"] {
        let env = |name: &str| (name != missing).then(|| "x".to_owned());
        assert!(settings(env).is_err_and(|error| error.contains(missing)));
    }
}

#[tokio::test]
async fn every_group_of_routes_toml_has_its_probe_here() {
    let probes: Vec<_> = include_str!("../../../routes.toml")
        .lines()
        .filter_map(|line| line.strip_prefix("probe = \"")?.strip_suffix('"'))
        .collect();
    assert!(!probes.is_empty());
    for path in probes {
        assert_ne!(
            get(path, Some(SECRET)).await.0,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
}

/// infra/vn-node/rs/eno-route.sh asks this way whether a route is here before it sends anyone to it.
#[tokio::test]
async fn a_method_nobody_uses_tells_a_known_path_from_an_unknown_one() {
    let probe = async |path: &str| {
        let request = Request::builder().method("PROBE").uri(path);
        let request = request
            .header("host", "eno.vn")
            .header("x-eno-edge", SECRET);
        let request = request.body(Body::empty()).unwrap();
        app(guard(), None).oneshot(request).await.unwrap()
    };
    let known = probe("/api/rs/healthz").await;
    assert_eq!(known.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(known.headers()["allow"], "GET,HEAD");
    assert_eq!(probe("/api/rs/nope").await.status(), StatusCode::NOT_FOUND);
}

/// Port 1 answers nobody.
#[tokio::test]
async fn a_configured_database_that_is_away_makes_the_slot_unready_and_nothing_else() {
    let db = database(|_| Some("postgres://eno_rust@127.0.0.1:1/x".to_owned())).unwrap();
    assert!(db.is_some());
    let app = app(guard(), db);
    let ask = async |path: &str| {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let res = app.clone().oneshot(request).await.unwrap();
        let status = res.status();
        let body = to_bytes(res.into_body(), 4096).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    };
    let (status, body) = ask("/readyz").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.ends_with(r#""failing":["database"]}"#), "{body}");
    assert_eq!(ask("/healthz").await.0, StatusCode::OK);
}

#[tokio::test]
async fn a_wrong_database_setting_stops_the_start_and_shows_no_password() {
    assert!(database(|_| None).unwrap().is_none());
    for url in ["", "nonsense", "postgres://u:hunter2@db.example.com/x"] {
        let error = database(|_| Some(url.to_owned())).unwrap_err();
        assert!(error.starts_with("ENO_RS_DATABASE_URL"), "{error}");
        assert!(!error.contains("hunter2"), "{error}");
    }
}
