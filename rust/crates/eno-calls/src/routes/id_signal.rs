//! `src/app/api/calls/[id]/signal/route.ts`; unit `area:calls#1`, note `area-calls-1.md`.
//!
//! What one phone sends the other during a call: descriptions, candidates, hold, resume, end. It is checked, cleaned, stored and sent on.
//!
//! ⛔ No description, candidate or key goes into a log. Only counts do: a wrong list of relay addresses would fail every call in silence.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::calls_types::CallState;
use eno_core::cx::Cx;
use eno_guard::{ApiError, Json, code};
use serde_json::{Value, json};

use super::id::{
    Asked, Failure, bad_request, call_gone, conflict, end_by_participant, for_person, only_post,
    per_minute, relay_allow_list,
};
use crate::{
    protocol::{ParseError, Payload, parse_event},
    server_http::read_json_capped,
    server_session::{RelayOutcome, relay_client_event},
    server_signal::{Sanitized, sanitize_client_event},
};

/// A description of 64 KB and a plan fit in.
const MAX_BODY_CHARS: usize = 96 * 1024;

pub fn routes() -> Router<Cx> {
    let signal = for_person(per_minute("calls:signal", 300), signal);
    Router::new().route("/api/calls/{id}/signal", only_post(signal))
}

async fn signal(asked: Asked, request: Request) -> Result<Response, Failure> {
    let said = pass_on(asked, request).await?;
    Ok(Json(said).into_response())
}

async fn pass_on(asked: Asked, request: Request) -> Result<Value, Failure> {
    let (head, body) = request.into_parts();
    let body = read_json_capped(&head.headers, body, MAX_BODY_CHARS).await?;
    let event = parse_event(&body).map_err(|error| match error {
        ParseError::UnsupportedVersion(_) => conflict(code!("protocol_mismatch")),
        ParseError::Invalid => bad_request(),
    })?;
    // Letter by letter, as the other phone compares it.
    if event.is_server_kind() || event.call_id != asked.id {
        return Err(bad_request());
    }
    let (row, role) = asked.call().await?;
    let cx = &asked.cx;
    if row.state == CallState::Ended {
        return Err(call_gone());
    }
    if let Payload::End { reason } = event.payload {
        let ended = end_by_participant(cx, &row, role, asked.me, &event.tab_id, reason).await?;
        return Ok(json!({ "ok": true, "ended": ended.is_some() }));
    }

    let kind = event.kind();
    let relays = relay_allow_list(cx, row.relay_provider);
    let Sanitized::Clean(clean) = sanitize_client_event(event, &relays) else {
        let refusal = ApiError::new(code!("invalid_sdp"), StatusCode::BAD_REQUEST);
        return Err(refusal.into());
    };
    let before = clean.before;
    if clean.lost_all {
        let provider = row.relay_provider.as_str();
        tracing::warn!(op = "calls.relay.candidates_dropped", call_id = %row.id, kind, before, provider);
    }
    let dropped = json!({ "ok": true, "dropped": true });
    let Some(event) = clean.event else {
        return Ok(dropped);
    };
    match relay_client_event(cx, row.id, asked.me, event).await? {
        RelayOutcome::Gone => Err(call_gone()),
        RelayOutcome::WrongTab => Err(conflict(code!("wrong_tab"))),
        RelayOutcome::Full => {
            tracing::warn!(op = "calls.signal.candidates_full", call_id = %row.id, before);
            Ok(dropped)
        }
        RelayOutcome::Duplicate => Ok(json!({ "ok": true, "duplicate": true })),
        RelayOutcome::Relayed => Ok(json!({ "ok": true, "duplicate": false })),
    }
}
