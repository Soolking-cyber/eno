//! `src/app/api/auth/providers/route.ts`; unit `area:auth#2`, note `area-auth-2.md`.
//!
//! Which of the optional ways to sign in are on, today only Facebook, for a sign-in form on a page that does not know it yet. Public: the
//! auth server tells anyone the same.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::State,
    http::header::CACHE_CONTROL,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use serde_json::json;

use crate::facebook::FacebookProbe;

pub fn routes() -> Router<Cx> {
    let probe = Arc::new(OnceLock::new());
    let get = async move |State(cx): State<Cx>| {
        let probe = probe.get_or_init(|| FacebookProbe::new(&cx.config, cx.fetch.clone()));
        providers(probe).await
    };
    Router::new().route("/api/auth/providers", only_get(get))
}

async fn providers(probe: &FacebookProbe) -> Response {
    let facebook = probe.enabled().await;
    // Not for the CDN: there an "off" after a failure would stay longer than the minute the probe keeps it.
    let kept = [(CACHE_CONTROL, "private, max-age=60")];
    (kept, Json(json!({ "facebook": facebook }))).into_response()
}

#[cfg(test)]
#[path = "providers_tests.rs"]
pub(crate) mod tests;
