//! `src/app/api/webhooks/whatsapp/route.ts`; unit `area:webhooks#1`, note `area-webhooks-1.md`.
//!
//! Meta's webhook belongs to the services edition. ⛔ This one refuses the handshake too: a webhook that is confirmed and then drops each
//! message is hard to notice. The route has to be here all the same, or the address would be a webhook with the id `whatsapp`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, body::Body, http::StatusCode, response::IntoResponse};
use eno_core::cx::Cx;
use eno_guard::exports;

pub fn routes() -> Router<Cx> {
    let methods = exports().get(wrong_edition).post(wrong_edition).done();
    Router::new().route("/api/webhooks/whatsapp", methods)
}

/// Without a content type, as Bun and Next send it.
async fn wrong_edition() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, Body::from("wrong_edition"))
}
