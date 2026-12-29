//! `src/app/api/calls/[id]/decline/route.ts`; unit `area:calls#1`, note `area-calls-1.md`.
//!
//! The person who is called says no, on one device for all of them. The caller hears `unavailable`, as for busy and for no answer.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    response::{IntoResponse, Response},
};
use eno_base::calls_types::{CallEndReason, CallRole, CallState};
use eno_core::cx::Cx;
use eno_guard::Json;
use serde_json::{Value, json};

use super::id::{
    Asked, Failure, bad_request, body_json, for_person, not_found, only_post, owe_after_end,
    per_minute, strict,
};
use crate::server_session::{EndInput, end_call};

pub fn routes() -> Router<Cx> {
    let decline = for_person(per_minute("calls:decline", 30), decline);
    Router::new().route("/api/calls/{id}/decline", only_post(decline))
}

async fn decline(asked: Asked, request: Request) -> Result<Response, Failure> {
    let body = body_json(request).await?;
    let no_microphone = no_microphone(&body).ok_or_else(bad_request)?;
    let (row, role) = asked.call().await?;
    if role != CallRole::Callee {
        return Err(not_found());
    }
    let mut ended = None;
    // ⚠️ One device could not open its microphone. That is no refusal: the others go on ringing.
    if !no_microphone {
        let input = EndInput {
            call_id: row.id,
            reason: CallEndReason::Declined,
            from_states: Some(&[CallState::Ringing]),
            profile_id: Some(asked.me),
        };
        ended = end_call(&asked.cx, input).await?;
    }
    let answer = Json(json!({ "ended": ended.is_some() })).into_response();
    if let Some(call) = ended {
        owe_after_end(&asked.cx, call, CallEndReason::Declined);
    }
    Ok(answer)
}

/// `{ reason?: 'declined' | 'media' }`: whether it is `media`. `None`: another body.
fn no_microphone(body: &Value) -> Option<bool> {
    match strict(body, &["reason"])?.get("reason") {
        None => Some(false),
        Some(reason) => match reason.as_str()? {
            "declined" => Some(false),
            "media" => Some(true),
            _ => None,
        },
    }
}
