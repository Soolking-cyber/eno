//! `src/app/api/well-known/oauth-protected-resource/mcp-chatgpt/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! The address of the MCP server for the ChatGPT app.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::State, response::Response};
use eno_core::cx::Cx;
use eno_guard::only_get;
use eno_oauth::protected_resource::Resource;

use super::well_known_oauth_protected_resource::document;

async fn get(State(cx): State<Cx>) -> Response {
    document(&cx, Resource::McpChatgpt)
}

pub fn routes() -> Router<Cx> {
    Router::new().route(
        "/api/well-known/oauth-protected-resource/mcp-chatgpt",
        only_get(get),
    )
}
