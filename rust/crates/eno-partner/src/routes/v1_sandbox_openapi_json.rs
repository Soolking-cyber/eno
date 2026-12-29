//! `src/app/api/v1/sandbox/openapi.json/route.ts`; unit `area:v1#2`, note `area-v1-2.md`.
//!
//! The description of the sandbox alone: the whole document is longer than what the fetch tool of an agent reads.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    http::header,
    response::{IntoResponse, Response},
};
use eno_guard::{JSON_CONTENT_TYPE, only_get};

use super::v1_openapi_json::openapi_sandbox;

/// More precise than the paths of [`super::v1_sandbox_path`], so it wins over them wherever it is merged.
pub fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route("/api/v1/sandbox/openapi.json", only_get(document))
}

async fn document() -> Response {
    let headers = [
        (header::CONTENT_TYPE.as_str(), JSON_CONTENT_TYPE),
        (header::CACHE_CONTROL.as_str(), "public, max-age=3600"),
        ("x-sandbox", "true"),
    ];
    (headers, openapi_sandbox()).into_response()
}
