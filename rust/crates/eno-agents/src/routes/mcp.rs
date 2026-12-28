//! `src/app/api/mcp/route.ts`; unit `area:mcp#2`, note `area-mcp-2.md`.

use axum::Router;
use axum::routing::MethodRouter;
use eno_core::cx::Cx;

pub fn routes() -> Router<Cx> {
    todo!()
}

/// The addresses that share the signed-in server's handlers (`route.ts` picks by the path).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    Main,
    Chatgpt,
    Ads,
}

/// GET, POST and OPTIONS as they answer at one address.
pub fn methods(at: At) -> MethodRouter<Cx> {
    todo!()
}
