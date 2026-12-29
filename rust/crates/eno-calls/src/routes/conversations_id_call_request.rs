//! `src/app/api/conversations/[id]/call-request/route.ts`; unit `area:conversations#1`, note `area-conversations-1.md`.
//!
//! "… would like to call you": a card in the thread with a button for the yes, a row in the bell and a push. Whoever asks passes every
//! check of a call but that yes, may ask once a day in a thread, and says yes to being called back.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::{
    Router,
    extract::{Path, Request, State},
    http::StatusCode,
};
use eno_base::calls_types::CallMedia;
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{Limit, code, exports};
use serde_json::{Value, json};
use uuid::Uuid;

#[cfg(test)]
use super::conversations_id_call::stand_ins::{
    call_permit, has_call_consent, set_call_consent, write_call_request,
};
use super::conversations_id_call::{Auth, Refusal, for_user, no, thread_of};
use crate::server_eligibility::CALL_CONSENT_IMPLIED_VERSION;
#[cfg(not(test))]
use crate::{
    server_cards::write_call_request,
    server_eligibility::{call_permit, has_call_consent, set_call_consent},
};

const LIMIT: Limit = Limit {
    bucket: "calls:request",
    max: 10,
    window_sec: 3600,
    strict: false,
};
const DAY: Duration = Duration::from_secs(86_400);

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let ask = async |me, _| {
            let own = cx.clone();
            // To its end, also when the visitor leaves: the day would be used up without a card.
            cx.db
                .run_to_end(async move { ask(&own, me, &id).await })
                .await
        };
        for_user(&cx, &auth, &LIMIT, request, ask).await
    };
    let route = exports().post(post).done();
    Router::new().route("/api/conversations/{id}/call-request", route)
}

async fn ask(cx: &Cx, me: Uuid, id: &str) -> Result<Value, Refusal> {
    let thread = thread_of(cx, id).await?;
    let permit = call_permit(cx, &thread, me, CallMedia::Audio, DbTime::now()).await??;
    let callee = permit.callee_id;
    if has_call_consent(cx, &thread.id, callee, me).await? {
        return Ok(json!({ "requested": false, "alreadyAllowed": true }));
    }
    let key = format!("callreq:{}:{me}", thread.id);
    // A store that is down is an error, not "you have asked already".
    if !cx.db.kv().set_if_absent(&key, &1, Some(DAY)).await? {
        return no(
            code!("call_request_cooldown"),
            StatusCode::TOO_MANY_REQUESTS,
        );
    }
    if let Err(refusal) = card(cx, &thread.id, me, callee).await {
        if let Err(error) = cx.db.kv().delete(&key).await {
            tracing::error!(%error, op = "calls.request.release");
        }
        return Err(refusal);
    }
    Ok(json!({ "requested": true, "alreadyAllowed": false }))
}

/// First the yes of whoever asks, which may be written twice; then the card, so that a second try after a failure makes one card.
async fn card(cx: &Cx, thread: &str, me: Uuid, callee: Uuid) -> Result<(), Refusal> {
    let words = CALL_CONSENT_IMPLIED_VERSION;
    set_call_consent(cx, thread, me, callee, true, words).await?;
    if write_call_request(cx, thread, me, callee).await? {
        Ok(())
    } else {
        Err(Refusal::not_found())
    }
}
