//! `src/app/api/calls/ringing/route.ts`; unit `area:calls#1`, note `area-calls-1.md`.
//!
//! Is somebody ringing me? For a page that was loading or offline when the broadcast went out.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use serde_json::json;

use super::id::{Asked, Failure, for_person, per_minute};
use crate::server_session::ringing_call_for;

pub fn routes() -> Router<Cx> {
    let ringing = for_person(per_minute("calls:ringing", 60), ringing);
    Router::new().route("/api/calls/ringing", only_get(ringing))
}

/// The id alone: the ring screen reads the rest as it does after a broadcast.
async fn ringing(asked: Asked, _: Request) -> Result<Response, Failure> {
    let call = ringing_call_for(&asked.cx, asked.me).await?;
    Ok(Json(json!({ "callId": call })).into_response())
}
