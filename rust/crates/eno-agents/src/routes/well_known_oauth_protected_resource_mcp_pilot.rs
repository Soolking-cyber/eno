//! `src/app/api/well-known/oauth-protected-resource/mcp-pilot/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! The checkout pilot's address of the MCP server.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::State, response::Response};
use eno_core::cx::Cx;
use eno_guard::only_get;
use eno_oauth::protected_resource::Resource;

use super::well_known_oauth_protected_resource::document;

async fn get(State(cx): State<Cx>) -> Response {
    document(&cx, Resource::McpPilot)
}

pub fn routes() -> Router<Cx> {
    Router::new().route(
        "/api/well-known/oauth-protected-resource/mcp-pilot",
        only_get(get),
    )
}
