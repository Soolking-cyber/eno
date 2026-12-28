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
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{ApiError, Json, code, exports};
use eno_session::admin::Caller;
use serde_json::json;

use super::keys::{Auth, business, business_only, caller, finished, shop_of};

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
    let Some(profile) = business(caller).await? else {
        return Ok(business_only());
    };
    let Some(shop) = shop_of(db, profile.id).await? else {
        let refusal = ApiError::new(code!("no_storefront"), StatusCode::FORBIDDEN);
        return Ok(refusal.into_response());
    };
    let not_found = || ApiError::new(code!("not_found"), StatusCode::NOT_FOUND).into_response();
    // Postgres holds no NUL.
    let Some(id) = id.filter(|id| !id.contains('\0')) else {
        return Ok(not_found());
    };
    let key: Option<(Option<String>, Option<DbTime>)> =
        sqlx::query_as(r#"SELECT "sellerId", "revokedAt" FROM "ApiKey" WHERE "id" = $1"#)
            .bind(&id)
            .fetch_optional(db)
            .await
            .map_err(DbError::from)?;
    let Some((Some(owner), revoked_at)) = key else {
        return Ok(not_found());
    };
    if owner != shop {
        return Ok(not_found());
    }
    // A sign-in that waits for its code has a date here, too: it stays as it is, as in TypeScript.
    if revoked_at.is_none() {
        // It goes on if the visitor leaves.
        let own = db.clone();
        let written = db.run_to_end(async move { mark_revoked(&own, &id).await });
        if written.await? == 0 {
            return Err(Error::Other("the key is gone".to_owned()));
        }
    }
    Ok(Json(json!({ "ok": true })).into_response())
}

async fn mark_revoked(db: &Db, id: &str) -> Result<u64, DbError> {
    let written = sqlx::query(r#"UPDATE "ApiKey" SET "revokedAt" = $1 WHERE "id" = $2"#)
        .bind(DbTime::now())
        .bind(id)
        .execute(db.one_write())
        .await?;
    Ok(written.rows_affected())
}
