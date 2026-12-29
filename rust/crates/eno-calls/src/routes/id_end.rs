//! `src/app/api/calls/[id]/end/route.ts`; unit `area:calls#1`, note `area-calls-1.md`.
//!
//! Hangs up, also from a page that closes (`sendBeacon`). A call that was over already is `{"ended":false}`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    response::{IntoResponse, Response},
};
use eno_base::calls_types::CallEndReason;
use eno_core::cx::Cx;
use eno_guard::Json;
use serde_json::{Value, json};

use super::id::{
    Asked, Failure, bad_request, body_json, end_by_participant, for_person, only_post, per_minute,
    strict, tab_id,
};

pub fn routes() -> Router<Cx> {
    let end = for_person(per_minute("calls:end", 60), end);
    Router::new().route("/api/calls/{id}/end", only_post(end))
}

async fn end(asked: Asked, request: Request) -> Result<Response, Failure> {
    let body = body_json(request).await?;
    let (tab, reason) = read(&body).ok_or_else(bad_request)?;
    let (row, role) = asked.call().await?;
    let ended = end_by_participant(&asked.cx, &row, role, asked.me, &tab, reason).await?;
    Ok(Json(json!({ "ended": ended.is_some() })).into_response())
}

/// `{ tabId, reason }`, with any reason there is: `end_by_participant` takes one that only the server gives for a hang-up.
fn read(body: &Value) -> Option<(String, CallEndReason)> {
    let fields = strict(body, &["tabId", "reason"])?;
    let reason = fields.get("reason")?.as_str()?.parse().ok()?;
    Some((tab_id(fields.get("tabId")?)?, reason))
}
