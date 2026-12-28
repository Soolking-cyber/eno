//! `src/app/api/connected-apps/[app]/route.ts`; unit `area:connected-apps#1`, note `area-connected-apps-1.md`.
//!
//! Disconnect: revokes every live grant of the app on the caller's account, on each device, so one tap ends its access at once: every call
//! of an app reads its grant. Revoked, not deleted: the record of the connection ages out with the grant.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Path, Request, State, rejection::PathRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{ApiError, Json, Limit, code, enforce, exports};
use eno_oauth::oauth_grant::{GRANT_PREFIX, pending_at};
use eno_session::admin::put_set_cookies;
use serde::Serialize;

use super::connected_apps::{Auth, caller, person, unhandled};

const LIMIT: Limit = Limit {
    bucket: "connected-apps-revoke",
    max: 30,
    window_sec: 60,
    strict: false,
};

#[derive(Serialize)]
struct Disconnected {
    disconnected: u64,
}

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let delete = async move |State(cx): State<Cx>,
                             app: Result<Path<String>, PathRejection>,
                             request: Request| {
        disconnect(cx, &auth, app.ok().map(|Path(app)| app), request).await
    };
    let route = exports().delete(delete).done();
    Router::new().route("/api/connected-apps/{app}", route)
}

/// `DELETE /api/connected-apps/{app}`. `app` is None where the address is no text.
async fn disconnect(cx: Cx, auth: &Auth, app: Option<String>, request: Request) -> Response {
    let Some(caller) = caller(&cx, auth, &request) else {
        return ApiError::auth_required().into_response();
    };
    let mut answer = match person(&caller).await {
        Some(id) => match revoke(&cx.db, id, app).await {
            Ok(disconnected) => Json(Disconnected { disconnected }).into_response(),
            Err(refusal) => refusal.into_response(),
        },
        None => ApiError::auth_required().into_response(),
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

async fn revoke(db: &Db, profile: &str, app: Option<String>) -> Result<u64, ApiError> {
    enforce(db, &LIMIT, profile).await?;
    let app = app.filter(|app| is_app_id(app));
    let app = app.ok_or(ApiError::bad_request())?;
    // It goes on if the visitor leaves.
    let (own, profile) = (db.clone(), profile.to_owned());
    let revoked = db.run_to_end(async move { revoke_app(&own, &profile, &app).await });
    match revoked.await {
        Ok(0) => Err(ApiError::new(code!("not_found"), StatusCode::NOT_FOUND)),
        Ok(count) => Ok(count),
        Err(error) => Err(unhandled(&error, "DELETE")),
    }
}

/// 10 hex digits: an app, by its client binding. 22: one agent registration, by its whole prefix.
fn is_app_id(text: &str) -> bool {
    matches!(text.len(), 10 | 22) && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// ⛔ A pending sign-in too (Allow pressed, code not yet redeemed): left alive, its code would connect the app again seconds later. One
/// statement, so that `redeem_code`, which turns only a pending row live, either comes too late or its row is revoked here.
async fn revoke_app(db: &Db, profile: &str, app: &str) -> Result<u64, DbError> {
    let revoked = sqlx::query(
        r#"UPDATE "ApiKey" SET "revokedAt" = $3
        WHERE "profileId" = $1::text::uuid AND "prefix" LIKE $2 AND ("revokedAt" IS NULL OR "revokedAt" = $4)"#,
    )
    .bind(profile)
    .bind(format!("{GRANT_PREFIX}{app}%"))
    .bind(DbTime::now())
    .bind(pending_at())
    .execute(db.one_write())
    .await?;
    Ok(revoked.rows_affected())
}
