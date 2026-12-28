//! `src/app/api/well-known/aasa/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! `/.well-known/apple-app-site-association`: which links open in the iOS app. A 404 until the owner sets `APPLE_TEAM_ID`, because Apple
//! would keep a wrong one.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use eno_oauth::protected_resource::Site;
use serde_json::{Value, json};

/// iOS takes the first that matches, so the ones that stay in the browser stand before `/*`.
fn association(app_id: &str) -> Value {
    json!({
        "applinks": {
            "details": [{
                "appIDs": [app_id],
                "components": [
                    { "/": "/auth*", "exclude": true },
                    { "/": "/signin*", "exclude": true },
                    { "/": "/_*", "exclude": true },
                    { "/": "/classroom*", "exclude": true },
                    { "/": "/concierge*", "exclude": true },
                    { "/": "/google-favorites*", "exclude": true },
                    { "/": "/*" },
                ],
            }],
        },
    })
}

async fn get(State(cx): State<Cx>) -> Response {
    let Some(app_id) = Site::from_config(&cx.config).apple_app_id else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers = [
        (header::CONTENT_TYPE, "application/json;charset=utf-8"),
        (header::CACHE_CONTROL, "public, max-age=3600"),
    ];
    (headers, Json(association(&app_id))).into_response()
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/well-known/aasa", only_get(get))
}

/// Of all the routes under `/api/well-known`.
#[cfg(test)]
#[path = "well_known_tests.rs"]
mod tests;
