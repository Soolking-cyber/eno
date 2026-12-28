//! `src/app/api/well-known/http-message-signatures-directory/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! The keys our bots sign with. The answer itself is signed for the host the signature was made for.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
};
use eno_base::mcp_read_capped::header_text;
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use eno_oauth::web_bot_auth::{
    DIRECTORY_CONTENT_TYPE, DIRECTORY_SIGNATURE, DIRECTORY_SIGNATURE_INPUT, directory_signed_for,
    key_directory,
};

async fn get(headers: HeaderMap) -> Response {
    let own = [
        (header::CONTENT_TYPE, DIRECTORY_CONTENT_TYPE),
        (header::CACHE_CONTROL, "public, max-age=86400"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    ];
    let signature = [
        ("signature-input", DIRECTORY_SIGNATURE_INPUT),
        ("signature", DIRECTORY_SIGNATURE),
    ];
    let signed = directory_signed_for(header_text(&headers, "host").as_deref());
    let body = Json(key_directory());
    if signed {
        (own, signature, body).into_response()
    } else {
        (own, body).into_response()
    }
}

pub fn routes() -> Router<Cx> {
    let path = "/api/well-known/http-message-signatures-directory";
    Router::new().route(path, only_get(get))
}
