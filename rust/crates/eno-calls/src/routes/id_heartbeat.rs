//! `src/app/api/calls/[id]/heartbeat/route.ts`; unit `area:calls#1`, note `area-calls-1.md`.
//!
//! "This tab is still in the call", every 15 seconds from each side. A tab that dies frees its owner within 45 seconds without any timer,
//! and each sign judges the call again: this is how the switch, a suspension or a block reaches a call that is already up.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;

use axum::{
    Router,
    extract::Request,
    response::{IntoResponse, Response},
};
use eno_base::calls_types::CallEndReason;
use eno_core::cx::Cx;
use eno_guard::{Json, code};
use js_compat::json;
use serde_json::{Value, json, value::RawValue};
use uuid::Uuid;

use super::{
    id::{
        Asked, Failure, bad_request, body_bytes, call_gone, conflict, for_person,
        live_call_refusal, only_post, owe_after_end, per_minute, tab_id,
    },
    id_state::{end_if_stale, of_this_version},
};
use crate::{
    server_session::{EndInput, HeartbeatInput, call_clock, end_call, heartbeat},
    server_telemetry_store::store_telemetry,
};

pub fn routes() -> Router<Cx> {
    let beat = for_person(per_minute("calls:heartbeat", 30), beat);
    Router::new().route("/api/calls/{id}/heartbeat", only_post(beat))
}

async fn beat(asked: Asked, request: Request) -> Result<Response, Failure> {
    let body = body_bytes(request).await?;
    let body = Body::read(&body).ok_or_else(bad_request)?;
    let (before, role) = asked.call().await?;
    let cx = &asked.cx;
    // Its phones can send each other nothing here any more, so a sign of life must not keep both busy for two hours.
    if !of_this_version(before.protocol_version) {
        end(cx, before.id, CallEndReason::ProtocolMismatch).await?;
        return Err(conflict(code!("protocol_mismatch")));
    }
    let input = HeartbeatInput {
        call_id: before.id,
        profile_id: asked.me,
        tab_id: body.tab_id,
        connected: body.connected,
    };
    let row = heartbeat(cx, input).await?.ok_or_else(call_gone)?;
    if let Some(summary) = body.telemetry {
        // Measurements never cost anybody a call.
        let stored = store_telemetry(&cx.db, &row.id.to_string(), role, &summary).await;
        if let Err(error) = stored {
            tracing::warn!(op = "calls.heartbeat.telemetry", call_id = %row.id, %error);
        }
    }
    if let Some(reason) = live_call_refusal(cx, row.caller_id, row.callee_id, row.media).await? {
        end(cx, row.id, reason).await?;
        return Err(call_gone());
    }
    // The two hours, and the other side's silence.
    if end_if_stale(cx, row.id).await? {
        return Err(call_gone());
    }
    let clock = call_clock(cx, row.id).await?;
    let left = clock.and_then(|clock| clock.cap_remaining_ms);
    Ok(Json(json!({ "state": row.state, "capInMs": left })).into_response())
}

async fn end(cx: &Cx, call_id: Uuid, reason: CallEndReason) -> Result<(), Failure> {
    let input = EndInput {
        call_id,
        reason,
        from_states: None,
        profile_id: None,
    };
    if let Some(call) = end_call(cx, input).await? {
        owe_after_end(cx, call, reason);
    }
    Ok(())
}

struct Body {
    tab_id: String,
    connected: bool,
    /// `null` counts as sent.
    telemetry: Option<Value>,
}

impl Body {
    /// `{ tabId, connected, telemetry? }`.
    ///
    /// ⚠️ The measurements are read on their own: a number that only JavaScript reads costs them, and not the call (decision 23).
    fn read(bytes: &[u8]) -> Option<Self> {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let text = String::from_utf8_lossy(bytes);
        let text = json::mend_surrogates(&text);
        let mut fields: HashMap<String, Box<RawValue>> = serde_json::from_str(&text).ok()?;
        let mut take = |name: &str| {
            let raw = fields.remove(name)?;
            Some(json::parse(raw.get()))
        };
        let body = Self {
            tab_id: tab_id(&take("tabId")?.ok()?)?,
            connected: take("connected")?.ok()?.as_bool()?,
            telemetry: take("telemetry").and_then(Result::ok),
        };
        fields.is_empty().then_some(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measurements_that_cannot_be_read_do_not_cost_the_beat() {
        let read = |text: &str| Body::read(text.as_bytes());
        let deep = "[".repeat(300) + &"]".repeat(300);
        for bad in ["1e999", r#"{"seq":-1e400}"#, &deep] {
            let body = format!(r#"{{"tabId":"t","connected":true,"telemetry":{bad}}}"#);
            let body = read(&body).map(|body| (body.connected, body.telemetry));
            assert_eq!(body, Some((true, None)), "{bad}");
        }
        for broken in ["{", "[1,]", "", "nul", r#""\x""#] {
            let body = format!(r#"{{"tabId":"t","connected":true,"telemetry":{broken}}}"#);
            assert!(read(&body).is_none(), "{broken}");
        }
        let null = read(r#"{"tabId":"t","connected":false,"telemetry":null}"#);
        assert_eq!(null.and_then(|body| body.telemetry), Some(Value::Null));
    }
}
