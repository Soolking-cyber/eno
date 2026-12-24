//! The eno.vn axum service. Routes are added one group at a time; nginx decides which paths reach this process.

use axum::{
    Json, Router,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;

/// Set by the image build. `dev` on a developer's machine.
pub const BUILD_SHA: &str = match option_env!("ENO_BUILD_SHA") {
    Some(sha) => sha,
    None => "dev",
};

#[derive(Serialize)]
struct Health {
    ok: bool,
    sha: &'static str,
}

/// The process is up. Never touches a dependency: a slow database must not make a restart loop.
async fn healthz() -> Response {
    let mut res = Json(Health {
        ok: true,
        sha: BUILD_SHA,
    })
    .into_response();
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// A path nginx sent here by mistake. The body names no route and no version.
async fn not_found() -> Response {
    let mut res = StatusCode::NOT_FOUND.into_response();
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

pub fn app() -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/api/rs/healthz", get(healthz))
        .fallback(not_found)
}
