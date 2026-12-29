//! `src/app/api/partner-inbox/counts/route.ts`; unit `area:partner-inbox#1`, note `area-partner-inbox-1.md`.
//!
//! For Reach's server: how many chats wait unread at the partner shops together, and where eno's team opens them. A number, no shop and no
//! customer. Off (404) until `PARTNER_INBOX_TOKEN` is set. Not the shared `route()` wrapper in TypeScript: a failed database is a bare 500.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt::Display;

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{ApiError, ErrorCode, Json, bare_500, code, only_get};
use eno_messages::{
    partner_chat_leads::{ReachToken, origin},
    partner_inbox::partner_inbox_counts,
};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Unread {
    unread_chats: i64,
    admin_url: String,
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/partner-inbox/counts", only_get(get))
}

async fn get(State(cx): State<Cx>, headers: HeaderMap) -> Response {
    let token = ReachToken::from_config(&cx.config, "PARTNER_INBOX_TOKEN");
    if let Some(refusal) = refused(token.as_ref(), &headers) {
        return refusal;
    }
    let answer = partner_inbox_counts(&cx).await.map(|counts| Unread {
        unread_chats: counts.unread_chats,
        admin_url: format!("{}/admin/partner-inbox", origin(&cx.config)),
    });
    answered(answer, "partner-inbox.counts")
}

/// 404 while the route has no token, 401 for a caller who does not send it. Shared with the leads, each with a token of its own.
pub(super) fn refused(token: Option<&ReachToken>, headers: &HeaderMap) -> Option<Response> {
    let Some(token) = token else {
        return Some(refusal(code!("not_found"), StatusCode::NOT_FOUND));
    };
    let wrong = || refusal(code!("unauthorized"), StatusCode::UNAUTHORIZED);
    (!token.sent_in(headers)).then(wrong)
}

pub(super) fn refusal(code: ErrorCode, status: StatusCode) -> Response {
    no_store(ApiError::new(code, status))
}

fn no_store(answer: impl IntoResponse) -> Response {
    let mut answer = answer.into_response();
    let value = HeaderValue::from_static("private, no-store");
    answer.headers_mut().insert(header::CACHE_CONTROL, value);
    answer
}

/// An error is what Next makes of a thrown one, a 500 with nothing in it: never a part of the answer.
pub(super) fn answered<T: Serialize>(
    answer: Result<T, impl Display>,
    op: &'static str,
) -> Response {
    match answer {
        Ok(answer) => no_store(Json(answer)),
        Err(error) => {
            tracing::error!(%error, op, "not answered");
            bare_500()
        }
    }
}
