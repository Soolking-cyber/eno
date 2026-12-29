//! `src/app/api/auth/carry/take/route.ts`; unit `area:auth#1`, note `area-auth-1.md`.
//!
//! `POST {t}`: the phone's own browser reads what `carry` keeps, as often as it asks: an answer can get lost. `done: true` drops it, once the
//! answers are in the form. `carry` is null when there is none, or not yet. Never a GET: the preview of a link must not touch it.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{ApiError, Json, Limit, exports};
use serde_json::{Value, json};

use super::carry::{body_within, token, unhandled};
use crate::{
    carry::{drop_carry, read_carry},
    native_auth::to_its_end,
};

/// A page asks up to 13 times.
const LIMIT: Limit = Limit {
    bucket: "auth-carry-take",
    max: 600,
    window_sec: 600,
    strict: false,
};

pub fn routes() -> Router<Cx> {
    let post = async |State(cx): State<Cx>, request: Request| {
        let db = cx.db.clone();
        to_its_end(&db, async move { take(&cx, request).await.into_response() }).await
    };
    Router::new().route("/api/auth/carry/take", exports().post(post).done())
}

async fn take(cx: &Cx, request: Request) -> Result<Response, ApiError> {
    let body = body_within(cx, &LIMIT, request).await?;
    let token = token(&body).ok_or(ApiError::bad_request())?;
    let carry = match body.get("done") {
        None => read_carry(&cx.db, token).await.map_err(unhandled)?,
        Some(Value::Bool(true)) => {
            drop_carry(&cx.db, token).await.map_err(unhandled)?;
            None
        }
        Some(_) => return Err(ApiError::bad_request()),
    };
    Ok(Json(json!({ "carry": carry })).into_response())
}
