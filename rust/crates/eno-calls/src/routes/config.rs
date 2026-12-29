//! `src/app/api/calls/config/route.ts`; unit `area:calls#1`, note `area-calls-1.md`.
//!
//! Is calling on for me? A phone shows nothing of calls when it is not. Whether one conversation may carry a call is another question.
//!
//! ⛔ No limit, on purpose: one for people who are not signed in would count by address, and in Vietnam thousands of phones share one.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::header,
    response::{IntoResponse, Response},
};
use eno_base::calls_types::CALL_PROTOCOL_VERSION;
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use serde::Serialize;

use super::id::{Failure, Visit, calls_enabled_for, for_anybody, person, relay_configured};

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/calls/config", only_get(for_anybody(config)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Switch<'a> {
    enabled: bool,
    video: bool,
    protocol_version: u32,
    /// Whom the answer is for. The phone keeps it a minute under this id, so that it is not taken for another account's.
    user_id: Option<&'a str>,
}

async fn config(visit: Visit, _: Request) -> Result<Response, Failure> {
    let user_id = visit.caller.profile_id().await;
    let mut switch = Switch {
        enabled: false,
        video: false,
        protocol_version: CALL_PROTOCOL_VERSION,
        user_id,
    };
    // Nobody signed in: no question to the database, and never a 401, because a chat page asks as it loads.
    if let Some(me) = user_id.filter(|id| !id.is_empty()) {
        let (enabled, config) = calls_enabled_for(&visit.cx, person(me)?).await?;
        if enabled && relay_configured(&visit.cx, config.relay) {
            switch.enabled = true;
            switch.video = config.video;
        }
    }
    // A browser keeps answers by address, not by who is signed in.
    let no_store = [(header::CACHE_CONTROL, "no-store")];
    Ok((no_store, Json(switch)).into_response())
}
