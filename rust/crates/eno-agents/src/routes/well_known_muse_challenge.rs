//! `src/app/api/well-known/muse-challenge/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! Shows Muse that the site is ours: the last segment of the public path again.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::header, response::IntoResponse};
use eno_core::cx::Cx;
use eno_guard::only_get;

const TOKEN: &str =
    "muse-challenge=bdbd554b70789a33184fa5931210498ed27535f6a3524a4c77fff7d4df019627";

async fn get() -> impl IntoResponse {
    let headers = [
        (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
        (header::CACHE_CONTROL, "public, max-age=300"),
    ];
    (headers, TOKEN)
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/well-known/muse-challenge", only_get(get))
}
