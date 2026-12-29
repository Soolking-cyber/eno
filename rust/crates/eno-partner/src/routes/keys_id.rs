//! `src/app/api/keys/[id]/route.ts`; unit `area:keys#1`, note `area-keys-1.md`.
//!
//! Revokes a key for good, and at once: every call with it reads its row.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Path, Request, State, rejection::PathRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, sqlx};
use eno_guard::{ApiError, Json, code, exports};
use eno_session::admin::Caller;
use serde_json::json;

use super::keys::{Auth, business, business_only, caller, finished, has_shop};
use crate::webhook_endpoints::Member;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let delete = async move |State(cx): State<Cx>,
                             id: Result<Path<String>, PathRejection>,
                             request: Request| {
        let caller = caller(&cx, &auth, &request);
        let id = id.ok().map(|Path(id)| id);
        let answer = revoke(&cx.db, caller.as_ref(), id).await;
        finished(caller.as_ref(), answer)
    };
    Router::new().route("/api/keys/{id}", exports().delete(delete).done())
}

/// `id` is None where the address is no text.
async fn revoke(db: &Db, caller: Option<&Caller>, id: Option<String>) -> Result<Response, Error> {
    let Some(who) = business(caller).await? else {
        return Ok(business_only());
    };
    if !has_shop(db, who.id).await? {
        let refusal = ApiError::new(code!("no_storefront"), StatusCode::FORBIDDEN);
        return Ok(refusal.into_response());
    }
    // Postgres holds no NUL.
    let found = match id.filter(|id| !id.contains('\0')) {
        Some(id) => {
            // It goes on if the visitor leaves.
            let own = db.clone();
            let ended = db.run_to_end(async move { end(&own, who, id).await });
            ended.await?
        }
        None => false,
    };
    if !found {
        return Ok(ApiError::new(code!("not_found"), StatusCode::NOT_FOUND).into_response());
    }
    Ok(Json(json!({ "ok": true })).into_response())
}

/// By a function of `scripts/rust-login-partner-writes.sql`. False: the shop has no such key. A sign-in that waits for its code has a date
/// already, and stays as it is, as in TypeScript.
async fn end(db: &Db, who: Member, id: String) -> Result<bool, DbError> {
    let end = sqlx::query_scalar("SELECT public.own_api_key_end($1, $2, $3)");
    let end = end.bind(who.id).bind(who.session).bind(id);
    Ok(end.fetch_one(db.one_write()).await?)
}
