//! The layer around a router: what a route gets to see, and what goes back.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    extract::{DefaultBodyLimit, Request},
    http::{HeaderMap, StatusCode, Uri, header},
    middleware::from_fn_with_state,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use eno_guard::{ClientIp, Guard, Json, Secret, Settings, code, read_json, read_json_within};
use tower::{Layer, ServiceExt};

const EDGE: (&str, &str) = ("x-eno-edge", "s3cret");

async fn seen(uri: Uri, headers: HeaderMap, Extension(ip): Extension<ClientIp>) -> String {
    format!("{uri} {} {}", ip.0, headers.contains_key("x-eno-edge"))
}
async fn size(request: Request) -> Response {
    read_json(request).await.map(Json).into_response()
}

async fn larger(request: Request) -> Response {
    let body = read_json_within(request, 64 << 20).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")));
    body.map(Json).into_response()
}

async fn ask(request: axum::http::request::Builder, body: impl Into<Body>) -> Response {
    let own = [(header::X_FRAME_OPTIONS, "DENY"), (header::VARY, "accept")];
    let routes = Router::new()
        .route("/api/seen", get(seen))
        .route("/api/well-known/ucp", get(seen))
        .route("/api/own", get(move || async move { (own, "x") }))
        .route("/api/size", post(size))
        .route(
            "/api/large",
            post(size).layer(DefaultBodyLimit::max(200_000)),
        )
        .route("/api/larger", post(larger))
        .route("/api/translate", post(larger))
        .route("/api/upload", post(larger))
        .route("/api/calls/{id}/signal", post(larger))
        .route("/api/seller/identity/documents", post(larger))
        .route("/api/seller/verification", post(larger))
        .route("/api/seller/verification/documents", post(larger))
        .route("/api/ai/classify", post(larger))
        .route("/api/ai/visual-search", post(larger))
        .route("/api/ai/concierge", post(larger))
        .route("/api/ai/rephrase", post(larger))
        .route("/api/v1/listings", post(larger))
        .route("/api/v1/listings/{id}", post(larger))
        .route("/api/v1/listings/{id}/status", post(larger))
        .route("/api/v1/media", post(larger))
        .route("/api/v1/shop", post(larger))
        .route("/privacy", get(|| async { "a page" }));
    let settings = Settings {
        edge_secret: Secret::new("s3cret"),
        app_review_gates: String::new(),
    };
    let guard = Arc::new(Guard::new(settings).unwrap());
    let app = from_fn_with_state(guard, eno_guard::guard).layer(routes);
    app.oneshot(request.body(body.into()).unwrap())
        .await
        .unwrap()
}

async fn text(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn a_route_sees_the_clean_path_the_visitor_and_no_secret() {
    let ask_for = |path: &str| {
        Request::get(path)
            .header(EDGE.0, EDGE.1)
            .header("cf-connecting-ip", "203.0.113.7")
    };
    let answer = ask(ask_for("/api/x/%2e%2e/seen?a=%20b"), "").await;
    assert_eq!(text(answer).await, "/api/seen?a=%20b 203.0.113.7 false");
    let answer = ask(ask_for("/.well-known/ucp?v=1"), "").await;
    assert_eq!(
        text(answer).await,
        "/api/well-known/ucp?v=1 203.0.113.7 false"
    );
}

#[tokio::test]
async fn an_address_that_came_around_the_edge_is_not_believed() {
    // `/.well-known` is open without the secret, so the request goes on; its address does not.
    let request = Request::get("/.well-known/ucp").header("cf-connecting-ip", "203.0.113.7");
    assert_eq!(
        text(ask(request, "").await).await,
        "/api/well-known/ucp off-edge false"
    );
    let twice = Request::get("/api/seen")
        .header(EDGE.0, EDGE.1)
        .header(EDGE.0, EDGE.1);
    assert_eq!(ask(twice, "").await.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_page_is_not_here_even_if_the_router_knows_it() {
    let answer = ask(Request::get("/privacy").header(EDGE.0, EDGE.1), "").await;
    assert_eq!(answer.status(), StatusCode::NOT_FOUND);
    assert_eq!(answer.headers()["cache-control"], "no-store");
    assert_eq!(text(answer).await, "");
}

#[tokio::test]
async fn security_headers_win_over_the_routes_own_and_vary_adds_up() {
    let request = Request::get("/api/own")
        .header(EDGE.0, EDGE.1)
        .header("origin", "https://localhost");
    let answer = ask(request, "").await;
    let headers = answer.headers();
    assert_eq!(headers["x-frame-options"], "SAMEORIGIN");
    assert_eq!(headers["access-control-allow-origin"], "https://localhost");
    let vary: Vec<_> = headers.get_all("vary").iter().collect();
    assert_eq!(vary, ["Origin", "accept"]);
    for name in [
        "strict-transport-security",
        "x-content-type-options",
        "content-security-policy",
        "reporting-endpoints",
    ] {
        assert!(headers.contains_key(name), "{name}");
    }
}

#[tokio::test]
async fn a_body_is_capped_whatever_the_route_allows_unless_the_guard_lets_more_through() {
    for (path, bytes, status) in [
        ("/api/size", 65_536, StatusCode::OK),
        ("/api/size", 65_537, StatusCode::PAYLOAD_TOO_LARGE),
        ("/api/large", 65_536, StatusCode::OK),
        ("/api/large", 65_537, StatusCode::PAYLOAD_TOO_LARGE),
        ("/api/larger", 65_537, StatusCode::PAYLOAD_TOO_LARGE),
        ("/api/translate", 1_048_576, StatusCode::OK),
        ("/api/translate", 1_048_577, StatusCode::PAYLOAD_TOO_LARGE),
        ("/api/upload", 25 << 20, StatusCode::OK),
        ("/api/calls/c1/signal", 294_912, StatusCode::OK),
        (
            "/api/calls/c1/signal",
            294_913,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        ("/api/seller/identity/documents", 25 << 20, StatusCode::OK),
        (
            "/api/seller/identity/documents",
            (25 << 20) + 1,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        (
            "/api/seller/verification/documents",
            (15 << 20) + 65_536,
            StatusCode::OK,
        ),
        (
            "/api/seller/verification/documents",
            (15 << 20) + 65_537,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        (
            "/api/seller/verification",
            65_537,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        ("/api/ai/classify", 13 << 20, StatusCode::OK),
        (
            "/api/ai/classify",
            (13 << 20) + 1,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        ("/api/ai/visual-search", 13 << 20, StatusCode::OK),
        (
            "/api/ai/visual-search",
            (13 << 20) + 1,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        ("/api/ai/concierge", 1 << 20, StatusCode::OK),
        (
            "/api/ai/concierge",
            (1 << 20) + 1,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        ("/api/ai/rephrase", 1 << 20, StatusCode::OK),
        (
            "/api/ai/rephrase",
            (1 << 20) + 1,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        ("/api/v1/listings", 10 << 20, StatusCode::OK),
        (
            "/api/v1/listings",
            (10 << 20) + 1,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        ("/api/v1/listings/bulk", 10 << 20, StatusCode::OK),
        ("/api/v1/listings/sync", 10 << 20, StatusCode::OK),
        ("/api/v1/listings/c1", 10 << 20, StatusCode::OK),
        (
            "/api/v1/listings/c1",
            (10 << 20) + 1,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        (
            "/api/v1/listings/c1/status",
            65_537,
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        ("/api/v1/media", 13 << 20, StatusCode::OK),
        ("/api/v1/shop", 10 << 20, StatusCode::OK),
    ] {
        let body = format!("\"{}\"", "a".repeat(bytes - 2));
        let answer = ask(Request::post(path).header(EDGE.0, EDGE.1), body).await;
        assert_eq!(answer.status(), status, "{path} {bytes}");
    }
}

#[tokio::test]
async fn a_body_that_is_not_quite_utf8_is_read_as_a_browser_reads_it() {
    let body = b"\xef\xbb\xbf\"a\xff\"".to_vec();
    let answer = ask(Request::post("/api/size").header(EDGE.0, EDGE.1), body).await;
    assert_eq!(text(answer).await, "\"a\u{fffd}\"");
}

#[test]
fn a_gate_nobody_knows_stops_the_start() {
    let gates = |list: &str| {
        Guard::new(Settings {
            edge_secret: None,
            app_review_gates: list.to_owned(),
        })
    };
    assert!(gates("ios-hide-kyc, ios-hide-visa,").is_ok());
    assert!(gates("ios-hide-kcy").is_err_and(|error| error.contains("ios-hide-kcy")));
}
