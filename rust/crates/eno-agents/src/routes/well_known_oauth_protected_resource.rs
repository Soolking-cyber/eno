//! `src/app/api/well-known/oauth-protected-resource/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! The REST API's, for every path behind `/.well-known/oauth-protected-resource` that is not one of the MCP server's.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use eno_oauth::protected_resource::{Resource, Site, protected_resource};

use super::well_known_ai_catalog::DOCUMENT;

/// The answer of all six routes.
pub(super) fn document(cx: &Cx, which: Resource) -> Response {
    let site = Site::from_config(&cx.config);
    (DOCUMENT, Json(protected_resource(&site, which))).into_response()
}

async fn get(State(cx): State<Cx>) -> Response {
    document(&cx, Resource::Rest)
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/well-known/oauth-protected-resource", only_get(get))
}
