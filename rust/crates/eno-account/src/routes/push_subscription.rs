//! `src/app/api/push/subscription/route.ts`; unit `area:push#1`, note `area-push-1.md`.
//!
//! Is this browser's subscription the caller's? A browser keeps it when another account signs in, and the page then drops it: the notices of
//! one person must not show on a device another one uses. Nothing is written, so the caller is read from the token alone.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use eno_guard::{ApiError, Json, exports};
use eno_session::admin::{Caller, put_set_cookies};
use eno_trust::push::is_allowed_push_endpoint;
use serde::Serialize;
use uuid::Uuid;

use super::push_subscribe::{Auth, Refusal, caller, read_body};

const PATH: &str = "/api/push/subscription";

#[derive(Serialize)]
struct Owned<'a> {
    /// The account this answer is for: the page acts only while that is still the one signed in.
    me: &'a str,
    mine: bool,
    /// Somebody has it. Whose it is stays untold.
    known: bool,
}

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, request: Request| post(&cx, &auth, request).await;
    Router::new().route(PATH, exports().post(post).done())
}

async fn post(cx: &Cx, auth: &Auth, request: Request) -> Response {
    // `getCurrentProfileId()` never throws: without a sign-in service nobody is signed in.
    let Some(caller) = caller(cx, auth, &request, PATH) else {
        return ApiError::auth_required().into_response();
    };
    let mut answer = match owned(&cx.db, &caller, request).await {
        Ok(owned) => Json(owned).into_response(),
        Err(refusal) => refusal.answer(PATH),
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

async fn owned<'a>(db: &Db, caller: &'a Caller, request: Request) -> Result<Owned<'a>, Refusal> {
    let me = caller.profile_id().await.filter(|id| !id.is_empty());
    let me = me.ok_or(ApiError::auth_required())?;
    let body = read_body(request).await?;
    // Only a text, unlike in the other routes.
    let endpoint = body.get("endpoint").and_then(|endpoint| endpoint.as_str());
    let endpoint = endpoint.filter(|url| is_allowed_push_endpoint(url));
    let owner = owner(db, endpoint.ok_or(Refusal::InvalidBody)?).await?;
    Ok(Owned {
        me,
        mine: owner.flatten().is_some_and(|id| id.to_string() == me),
        known: owner.is_some(),
    })
}

/// Outer None: no such row. Inner None: its account was deleted.
async fn owner(db: &Db, endpoint: &str) -> Result<Option<Option<Uuid>>, DbError> {
    // Postgres takes no text with a NUL, so no row has one (DECISIONS-2 27).
    if endpoint.contains('\0') {
        return Ok(None);
    }
    Ok(
        sqlx::query_scalar(r#"SELECT "profileId" FROM "PushSubscription" WHERE endpoint = $1"#)
            .bind(endpoint)
            .fetch_optional(db)
            .await?,
    )
}
