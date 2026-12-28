//! `src/app/api/mcp/clients/grok-build/route.ts`; unit `area:mcp#1`, note `area-mcp-1.md`.
//!
//! A client metadata document. Nothing is read from the request.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};

use crate::routes::mcp_clients_grok::oauth;

async fn get(State(cx): State<Cx>) -> Response {
    let headers = [
        (header::CACHE_CONTROL, "public, max-age=3600"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    ];
    (headers, Json(oauth(&cx).grok_build_client_document())).into_response()
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/mcp/clients/grok-build", only_get(get))
}
