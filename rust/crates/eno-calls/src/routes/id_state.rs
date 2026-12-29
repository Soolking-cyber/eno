//! `src/app/api/calls/[id]/state/route.ts`; unit `area:calls#1`, note `area-calls-1.md`.
//!
//! What the database knows of a call, for a phone that may have missed a broadcast. It asks every two seconds while the call is not up.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::header,
    response::{IntoResponse, Response},
};
use eno_base::calls_types::{CALL_PROTOCOL_VERSION, CallState};
use eno_core::cx::Cx;
use eno_guard::{Json, code, only_get};
use uuid::Uuid;

use super::id::{Asked, Failure, conflict, for_person, owe_after_end, per_minute};
use crate::server_session::{SweepOptions, load_call, snapshot_for, sweep_stale};

pub fn routes() -> Router<Cx> {
    let state = for_person(per_minute("calls:state", 120), state);
    Router::new().route("/api/calls/{id}/state", only_get(state))
}

async fn state(asked: Asked, _: Request) -> Result<Response, Failure> {
    let (mut row, role) = asked.call().await?;
    let cx = &asked.cx;
    // A phone that asks about a dead call learns it here and not from the next sweep.
    if row.state != CallState::Ended && end_if_stale(cx, row.id).await? {
        row = load_call(cx, row.id).await?.unwrap_or(row);
    }
    if !of_this_version(row.protocol_version) {
        return Err(conflict(code!("protocol_mismatch")));
    }
    let snapshot = snapshot_for(cx, &row, role).await?;
    let no_store = [(header::CACHE_CONTROL, "no-store")];
    Ok((no_store, Json(snapshot)).into_response())
}

/// Whether the phones of a call made by an older or newer build can go on with it here.
pub(super) fn of_this_version(version: i16) -> bool {
    u32::try_from(version) == Ok(CALL_PROTOCOL_VERSION)
}

/// Ends the call if it holds nobody any more. True when this did it.
pub(super) async fn end_if_stale(cx: &Cx, call: Uuid) -> Result<bool, Failure> {
    let only_this = SweepOptions {
        only_call: Some(call),
        limit: Some(1),
        ..SweepOptions::default()
    };
    let ended = sweep_stale(cx, only_this).await?;
    let any = !ended.is_empty();
    for one in ended {
        owe_after_end(cx, one.call, one.reason);
    }
    Ok(any)
}
