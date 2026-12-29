//! `src/app/api/calls/[id]/telemetry/route.ts`; unit `area:calls#1`, note `area-calls-1.md`.
//!
//! The last measurements of a call, sent as the page closes. The earlier ones come with the heartbeat.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::Json;
use serde_json::json;

use super::id::{Asked, Failure, bad_request, call_gone, for_person, only_post, per_minute};
use crate::{
    server_http::read_json_capped, server_session::call_clock,
    server_telemetry_store::store_telemetry,
};

/// How long after the end they are taken: 15 minutes.
const LATE_WINDOW_MS: i64 = 15 * 60_000;
const MAX_BODY_CHARS: usize = 16 * 1024;

pub fn routes() -> Router<Cx> {
    let telemetry = for_person(per_minute("calls:telemetry", 30), telemetry);
    Router::new().route("/api/calls/{id}/telemetry", only_post(telemetry))
}

/// A repeat is `ok` too: each number of a side is stored once.
async fn telemetry(asked: Asked, request: Request) -> Result<Response, Failure> {
    let (head, body) = request.into_parts();
    let summary = read_json_capped(&head.headers, body, MAX_BODY_CHARS).await?;
    let (row, role) = asked.call().await?;
    let cx = &asked.cx;
    if row.ended_at.is_some() {
        let clock = call_clock(cx, row.id).await?;
        let ago = clock.and_then(|clock| clock.ended_ago_ms);
        if ago.is_none_or(|ms| ms > LATE_WINDOW_MS) {
            return Err(call_gone());
        }
    }
    if !store_telemetry(&cx.db, &row.id.to_string(), role, &summary).await? {
        return Err(bad_request());
    }
    Ok(Json(json!({ "ok": true })).into_response())
}
