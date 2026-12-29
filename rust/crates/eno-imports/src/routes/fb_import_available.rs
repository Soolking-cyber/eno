//! `src/app/api/fb-import/available/route.ts`; unit `area:fb-import#1`, note `area-fb-import-1.md`.
//!
//! Whether Import from Facebook is on, for a visitor who is not signed in. Nothing about anyone.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::State, http::StatusCode};
use eno_auth::facebook::FacebookProbe;
use eno_core::cx::Cx;
use eno_guard::only_get;
use serde_json::json;

use super::fb_import::unkept;
use crate::fb_import_available::fb_import_on;

/// `probe`: the one of the service, which keeps the auth server's answer.
pub fn routes(probe: FacebookProbe) -> Router<Cx> {
    let get = async move |State(cx): State<Cx>| {
        let on = fb_import_on(&cx, &probe).await;
        unkept(StatusCode::OK, json!({ "on": on }))
    };
    Router::new().route("/api/fb-import/available", only_get(get))
}
