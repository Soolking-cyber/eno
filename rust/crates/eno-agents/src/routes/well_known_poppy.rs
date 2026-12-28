//! `src/app/api/well-known/poppy/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! `/.well-known/poppy.json`: what each scope lets an agent do and how much harm it can do with it.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use eno_oauth::{oauth::SIGN_IN_SCOPES, protected_resource::Site};
use eno_partner::oauth_agent_scope_text::scope_text;
use serde_json::{Map, Value, json};

/// An agent cannot be granted the first two, so the page where a person agrees has no words for them.
fn words(scope: &str) -> Option<&'static str> {
    match scope {
        "media:write" => Some("Upload images and receive a first-party URL to use in a listing"),
        "ads:write" => Some("Submit an ad creative for review and buy its run in the feed"),
        _ => scope_text(scope).map(|(en, _)| en),
    }
}

fn hint(scope: &str) -> Value {
    let changes = match scope {
        "media:write" => "reversible",
        "listings:write" | "ads:write" | "messages:write" => "irreversible",
        _ => "none",
    };
    json!({ "changes": changes, "personal_data": scope.starts_with("messages:") })
}

fn document(site: &Site) -> Value {
    let scopes = SIGN_IN_SCOPES.map(|scope| (scope.to_owned(), json!(words(scope))));
    let hints = SIGN_IN_SCOPES.map(|scope| (scope.to_owned(), hint(scope)));
    json!({
        "protocol_version": "1.0",
        "organization": { "name": site.company_en, "domain": site.host },
        "auth": { "scopes": Map::from_iter(scopes), "scope_hints": Map::from_iter(hints) },
        "web": {},
    })
}

async fn get(State(cx): State<Cx>) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "application/json;charset=utf-8"),
        (header::CACHE_CONTROL, "public, max-age=3600"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    ];
    let site = Site::from_config(&cx.config);
    (headers, Json(document(&site))).into_response()
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/well-known/poppy", only_get(get))
}
