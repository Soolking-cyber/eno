//! `src/app/api/well-known/agent-card/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! The A2A card, for `/.well-known/agent-card.json` and `/.well-known/agent.json`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::mcp_read_capped::header_text;
use eno_core::cx::Cx;
use eno_guard::{bare_500, only_get};
use eno_oauth::{protected_resource::Site, web_bot_auth::document_etag};
use js_compat::{json::stringify, text::trim};

use crate::a2a_agent::agent_card;

async fn get(State(cx): State<Cx>, headers: HeaderMap) -> Response {
    match stringify(&agent_card(&Site::from_config(&cx.config))) {
        Ok(body) => answer(&headers, body),
        Err(error) => {
            tracing::error!(%error, "the agent card could not be written");
            bare_500()
        }
    }
}

/// The card, or a 304 with the same headers for a client that has it.
pub(super) fn answer(asked: &HeaderMap, body: String) -> Response {
    let etag = document_etag(&body);
    let known = header_text(asked, "if-none-match").unwrap_or_default();
    let known = none_match_hits(&known, &etag);
    let headers = [
        (header::CONTENT_TYPE, "application/json".to_owned()),
        (header::CACHE_CONTROL, "public, max-age=3600".to_owned()),
        (header::ETAG, etag),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".to_owned()),
    ];
    if known {
        (StatusCode::NOT_MODIFIED, headers).into_response()
    } else {
        (headers, body).into_response()
    }
}

/// The edge makes a compressed answer's tag weak, so one `W/` is taken off.
fn none_match_hits(if_none_match: &str, etag: &str) -> bool {
    if_none_match.split(',').map(trim).any(|tag| {
        let tag = tag.strip_prefix("W/").unwrap_or(tag);
        tag == etag || tag == "*"
    })
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/well-known/agent-card", only_get(get))
}
