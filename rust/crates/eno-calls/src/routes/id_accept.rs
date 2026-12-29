//! `src/app/api/calls/[id]/accept/route.ts`; unit `area:calls#1`, note `area-calls-1.md`.
//!
//! The person who is called answers. Their tab has its microphone already: one that cannot listen must not take the call from the others.
//!
//! ⛔ From the moment the relay login exists, every way out without an answered call takes it back.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::{
    calls_card_text::ANSWERED_TEXT,
    calls_types::{CALL_PROTOCOL_VERSION, CallEndReason, CallMedia, CallRole, CallState},
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ApiError, Json, code};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::id::{
    Asked, Failure, after, bad_request, body_json, call_gone, call_permit, conflict, for_person,
    load_conversation_for_call, mint_relay_credential, not_found, only_post, owe_after_end,
    per_minute, replace_ring_push, revoke_relay_credential, strict, tab_id,
};
use crate::{
    server_eligibility::{CallRefusalCode, Refusal},
    server_http::{RelayForClient, capabilities_within_bound, relay_for_client},
    server_session::{AcceptInput, AcceptRefusal, EndInput, accept_call, end_call},
};

pub fn routes() -> Router<Cx> {
    let accept = for_person(per_minute("calls:accept", 30), accept);
    Router::new().route("/api/calls/{id}/accept", only_post(accept))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Accepted {
    relay: RelayForClient,
    conversation_id: String,
    media: CallMedia,
}

async fn accept(asked: Asked, request: Request) -> Result<Response, Failure> {
    let body = body_json(request).await?;
    let body = Body::read(&body).ok_or_else(bad_request)?;
    let (row, role) = asked.call().await?;
    let cx = asked.cx;
    if role != CallRole::Callee {
        return Err(not_found());
    }
    if body.version != f64::from(CALL_PROTOCOL_VERSION)
        || body.version != f64::from(row.protocol_version)
    {
        return Err(conflict(code!("protocol_mismatch")));
    }
    let caller = row
        .caller_id
        .filter(|_| row.state == CallState::Ringing)
        .ok_or_else(call_gone)?;
    let convo = load_conversation_for_call(&cx.db, &row.conversation_id).await?;
    let convo = convo.ok_or_else(call_gone)?;
    // ⛔ Judged again, and as the caller: a block, a suspension or the switch may have come while it rang.
    let permit = call_permit(&cx, &convo, caller, row.media, DbTime::now()).await?;
    if let Err(refusal) = permit {
        return refused(&cx, row.id, refusal).await;
    }

    let provider = row.relay_provider;
    let grant = mint_relay_credential(&cx, provider, DbTime::now()).await;
    let grant = grant.ok_or(ApiError::new(
        code!("relay_unavailable"),
        StatusCode::SERVICE_UNAVAILABLE,
    ))?;
    let input = AcceptInput {
        call_id: row.id,
        callee_id: asked.me,
        tab_id: body.tab_id,
        callee_caps: body.capabilities,
        callee_relay_user: grant.handle.clone(),
    };
    let accepted = accept_call(&cx, input).await;
    if !matches!(accepted, Ok(Ok(_))) {
        let (own, handle) = (cx.clone(), grant.handle.clone());
        let provider = grant.provider;
        after(&cx, "calls.revoke", async move {
            revoke_relay_credential(&own, provider, Some(&handle)).await;
        });
    }
    accepted?.map_err(|refusal| match refusal {
        AcceptRefusal::CallInProgress => conflict(code!("call_in_progress")),
        AcceptRefusal::CallGone => call_gone(),
    })?;
    let answer = Json(Accepted {
        relay: relay_for_client(&grant),
        conversation_id: row.conversation_id.clone(),
        media: row.media,
    });
    // "Incoming call" on the other lock screens.
    let own = cx.clone();
    after(&cx, "calls.answered_push", async move {
        replace_ring_push(&own, &row, ANSWERED_TEXT, true).await;
    });
    Ok(answer.into_response())
}

/// The call ends instead of being answered.
async fn refused(cx: &Cx, call_id: Uuid, refusal: Refusal) -> Result<Response, Failure> {
    let reason = if refusal.error == CallRefusalCode::Blocked {
        CallEndReason::Blocked
    } else {
        CallEndReason::Unavailable
    };
    let input = EndInput {
        call_id,
        reason,
        from_states: Some(&[CallState::Ringing]),
        profile_id: None,
    };
    if let Some(call) = end_call(cx, input).await? {
        owe_after_end(cx, call, reason);
    }
    let body = Json(json!({ "error": refusal.error }));
    Ok((refusal.status, body).into_response())
}

struct Body {
    version: f64,
    tab_id: String,
    capabilities: Option<Value>,
}

impl Body {
    /// `{ v, tabId, nonce?, capabilities? }`. An old tab still sends the nonce of version 1. It is allowed so that such a tab reads "reload to
    /// call" and not only that its body is wrong.
    fn read(body: &Value) -> Option<Self> {
        const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
        let fields = strict(body, &["v", "tabId", "nonce", "capabilities"])?;
        let whole = |v: &f64| v.fract() == 0.0 && v.abs() <= MAX_SAFE_INTEGER;
        let version = fields.get("v")?.as_f64().filter(whole)?;
        let nonce = fields.get("nonce").map(Value::as_str);
        // `z.string().max(64)` counts code points.
        if nonce.is_some_and(|nonce| nonce.is_none_or(|nonce| nonce.chars().count() > 64)) {
            return None;
        }
        let capabilities = fields.get("capabilities");
        if !capabilities_within_bound(capabilities) {
            return None;
        }
        Some(Self {
            version,
            tab_id: tab_id(fields.get("tabId")?)?,
            capabilities: capabilities.cloned(),
        })
    }
}
