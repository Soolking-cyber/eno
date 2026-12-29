//! `src/app/api/auth/carry/route.ts`; unit `area:auth#1`, note `area-auth-1.md`.
//!
//! `POST {t, carry}`: the first answers of a teacher's form, left here by an app's built-in browser at the moment it hands the page to the
//! phone's own, which fetches them with `take`. Nobody is signed in yet. See [`crate::carry`].
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    response::{IntoResponse, Response},
};
use eno_core::cx::{Cx, Error};
use eno_db::DbError;
use eno_guard::{ApiError, JSON_BODY_CAP, Json, Limit, code, enforce, exports, read_json_within};
use serde_json::{Value, json};

use super::handoff_claim::{is_production, visitor};
use crate::{
    carry::{canonical_carry, is_carry_token, put_carry},
    native_auth::to_its_end,
};

/// Wide: behind one address of a phone network are many people.
const LIMIT: Limit = Limit {
    bucket: "auth-carry",
    max: 60,
    window_sec: 600,
    strict: false,
};

pub fn routes() -> Router<Cx> {
    // The page that sends this is on its way out.
    let post = async |State(cx): State<Cx>, request: Request| {
        let db = cx.db.clone();
        to_its_end(
            &db,
            async move { carry(&cx, request).await.into_response() },
        )
        .await
    };
    Router::new().route("/api/auth/carry", exports().post(post).done())
}

async fn carry(cx: &Cx, request: Request) -> Result<Response, ApiError> {
    let body = body_within(cx, &LIMIT, request).await?;
    let token = token(&body).ok_or(ApiError::bad_request())?;
    // Written anew, with the answers of step 1 alone: nothing else in it is ever stored.
    let carry = body.get("carry").and_then(Value::as_str);
    let carry = carry
        .and_then(canonical_carry)
        .ok_or(ApiError::bad_request())?;
    let stored = put_carry(&cx.db, token, &carry).await.map_err(unhandled)?;
    Ok(Json(json!({ "ok": stored })).into_response())
}

/// `rateLimit` and the size of `body` in `route()`.
pub(super) async fn body_within(
    cx: &Cx,
    limit: &Limit,
    request: Request,
) -> Result<Value, ApiError> {
    if is_production(&cx.config) {
        enforce(&cx.db, limit, &visitor(&request)).await?;
    }
    let body = read_json_within(request, JSON_BODY_CAP).await;
    body.map_err(|fault| fault.or(code!("bad_request")))
}

pub(super) fn token(body: &Value) -> Option<&str> {
    let token = body.get("t")?.as_str()?;
    is_carry_token(token).then_some(token)
}

pub(super) fn unhandled(error: DbError) -> ApiError {
    Error::from(error).into()
}
