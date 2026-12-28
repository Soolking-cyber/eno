//! `src/app/api/mcp/chatgpt/route.ts`; unit `area:mcp#1`, note `area-mcp-1.md`.
//!
//! No code of its own: the TypeScript file hands out `POST`, `GET` and `OPTIONS` of `/api/mcp` again, at another address.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::Router;
use eno_core::cx::Cx;

use crate::routes::mcp::{AdPixels, At, McpDeps, methods};

pub fn routes<P: AdPixels>(deps: Arc<McpDeps<P>>) -> Router<Cx> {
    Router::new().route("/api/mcp/chatgpt", methods(At::Chatgpt, deps))
}
