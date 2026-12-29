//! `src/app/api/conversations/[id]/call-consent/route.ts`; unit `area:conversations#1`, note `area-conversations-1.md`.
//!
//! "Allow calls from this person": the yes of one side of a thread to the other, kept with its date and the version of the words, as the
//! law on personal data asks. It alone makes no call possible.
//!
//! ⛔ Taking the yes back is always possible for whoever gave it, also when the thread no longer carries calls, and such a yes is still
//! shown. Only giving it is checked and has a limit of its own.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Path, Request, State},
    http::StatusCode,
};
use eno_core::cx::Cx;
use eno_guard::{Limit, RateLimiter, code, exports};
use serde_json::{Value, json};
use uuid::Uuid;

#[cfg(test)]
use super::conversations_id_call::stand_ins::{
    counterpart_of, has_call_consent, set_call_consent, thread_permit_refusal,
};
use super::conversations_id_call::{Auth, Refusal, for_user, json_body, no, only, thread_of};
use crate::server_eligibility::CALL_CONSENT_COPY_VERSION;
#[cfg(not(test))]
use crate::server_eligibility::{
    counterpart_of, has_call_consent, set_call_consent, thread_permit_refusal,
};

const READ: Limit = Limit {
    bucket: "calls:consent:get",
    max: 120,
    window_sec: 60,
    strict: false,
};
const WRITE: Limit = Limit {
    bucket: "calls:consent",
    max: 300,
    window_sec: 3600,
    strict: false,
};
/// A yes alone, so that nobody who has used it up is kept from a no.
const GRANT: Limit = Limit {
    bucket: "calls:consent:grant",
    max: 30,
    window_sec: 3600,
    strict: false,
};

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let for_post = auth.clone();
    let get = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let read = async |me, _| both_ways(&cx, me, &id).await;
        for_user(&cx, &auth, &READ, request, read).await
    };
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let write = async |me, request| {
            let body = json_body(request).await?;
            let allow = only(&body, &["allow"]).and_then(|body| body.get("allow")?.as_bool());
            let allow = allow.ok_or(Refusal::bad_request())?;
            let own = cx.clone();
            let work = async move { answer(&own, me, &id, allow).await };
            cx.db.run_to_end(work).await
        };
        for_user(&cx, &for_post, &WRITE, request, write).await
    };
    let route = exports().get(get).post(post).done();
    Router::new().route("/api/conversations/{id}/call-consent", route)
}

/// What is stored, whatever the thread is now. Nobody's for a stranger and in a shop without an owner.
async fn both_ways(cx: &Cx, me: Uuid, id: &str) -> Result<Value, Refusal> {
    let thread = thread_of(cx, id).await?;
    let other = counterpart_of(&thread, me).filter(|&other| other != me);
    let (they, i) = match other {
        Some(other) => tokio::try_join!(
            has_call_consent(cx, &thread.id, other, me),
            has_call_consent(cx, &thread.id, me, other),
        )?,
        None => (false, false),
    };
    Ok(json!({ "theyAllowMe": they, "iAllowThem": i }))
}

async fn answer(cx: &Cx, me: Uuid, id: &str, allow: bool) -> Result<Value, Refusal> {
    let thread = thread_of(cx, id).await?;
    if allow {
        if let Some(refusal) = thread_permit_refusal(cx, &thread, me).await? {
            return Err(refusal.into());
        }
        if !cx.db.check(&GRANT, &me.to_string()).await.allowed {
            // Without the time to wait.
            return no(code!("rate_limited"), StatusCode::TOO_MANY_REQUESTS);
        }
    }
    if thread.buyer_profile_id != me && thread.seller_profile_id != Some(me) {
        return no(code!("not_participant"), StatusCode::FORBIDDEN);
    }
    if let Some(other) = counterpart_of(&thread, me).filter(|&other| other != me) {
        let words = CALL_CONSENT_COPY_VERSION;
        set_call_consent(cx, &thread.id, me, other, allow, words).await?;
    }
    Ok(json!({ "allow": allow }))
}
