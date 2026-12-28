//! `src/app/api/well-known/openai-apps-challenge/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! Shows OpenAI that the site is ours. The token alone, without a newline.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::header, response::IntoResponse};
use eno_core::cx::Cx;
use eno_guard::only_get;

const TOKEN: &str = "gcgUUJR1ts4EcPNBG7j_hby4gX4Ll0LmJp9S7artM5g";

async fn get() -> impl IntoResponse {
    let headers = [
        (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
        (header::CACHE_CONTROL, "public, max-age=300"),
    ];
    (headers, TOKEN)
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/well-known/openai-apps-challenge", only_get(get))
}
