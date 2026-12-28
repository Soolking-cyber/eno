//! `src/app/api/mcp/chatgpt/route.ts`; unit `area:mcp#1`, note `area-mcp-1.md`.
//!
//! No code of its own: the TypeScript file hands out `POST`, `GET` and `OPTIONS` of `/api/mcp` again, at another address.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use eno_core::cx::Cx;

use crate::routes::mcp::{At, methods};

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/mcp/chatgpt", methods(At::Chatgpt))
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "needs the handlers of /api/mcp (area:mcp#2, not ported)"]
    fn it_mounts() {
        let _ = super::routes();
    }
}
