//! `src/app/api/well-known/ucp/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! The profile of the shop for UCP clients. `application/json` without a charset: Next made the answer while it was built, under Node.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    http::header,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use serde_json::Value;

use crate::ucp_catalog::ucp_profile;

async fn get() -> Response {
    answer(ucp_profile())
}

pub(super) fn answer(profile: Value) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, "public, max-age=300"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    ];
    (headers, Json(profile)).into_response()
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/well-known/ucp", only_get(get))
}
