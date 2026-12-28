//! `src/app/api/notifications/route.ts`; unit `area:notifications#1`, note `area-notifications-1.md`.
//!
//! The bell. Every signed-in tab asks for it every 45 seconds, so of the caller only the token and whether its session is still on are read.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt::Display,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::State,
    http::{Method, StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use eno_base::{
    acting_account::acting_account_mismatch,
    notification_scope::{RECORD_ONLY_NOTIFICATION_TYPES, hidden_notification_types},
};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{ApiError, ClientIp, Json, code, exports, only_get};
use eno_session::admin::{Caller, put_set_cookies};
use eno_trust::unread::{UnreadError, conversation_unread};
use serde::Serialize;
use uuid::Uuid;

const PATH: &str = "/api/notifications";

pub(super) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let for_delete = auth.clone();
    let get = async move |State(cx): State<Cx>, request: Parts| list(cx, &auth, request).await;
    let delete = async move |State(cx): State<Cx>, request: Parts| {
        remove(cx, &for_delete, request, Target::All).await
    };
    let route = exports().get(get).delete(delete).done();
    Router::new().route(PATH, route)
}

/// Only the bell: deleting stays with Next.
pub fn reads() -> Router<Cx> {
    let auth = Auth::default();
    let get = async move |State(cx): State<Cx>, request: Parts| list(cx, &auth, request).await;
    Router::new().route(PATH, only_get(get))
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
struct Notice {
    id: String,
    r#type: String,
    title: String,
    body: Option<String>,
    actor_name: Option<String>,
    conversation_id: Option<String>,
    listing_id: Option<String>,
    url: Option<String>,
    read: bool,
    created_at: DbTime,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bell<'a> {
    /// The account this answer is for: the page drops one that arrives after the browser changed accounts.
    me: &'a str,
    notifications: Vec<Notice>,
    unread: i64,
    convo_unread: i64,
}

/// `GET /api/notifications`
async fn list(cx: Cx, auth: &Auth, request: Parts) -> Response {
    let Some(caller) = caller(&cx, auth, &request).map(Caller::asking_each_time) else {
        return ApiError::auth_required().into_response();
    };
    let mut answer = match bell(&cx, &caller, &request).await {
        Ok(bell) => Json(bell).into_response(),
        Err(refusal) => refusal.into_response(),
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

async fn bell<'a>(cx: &Cx, caller: &'a Caller, request: &Parts) -> Result<Bell<'a>, ApiError> {
    let me = person(caller).await.ok_or(ApiError::auth_required())?;
    let id = account(me, request)?;
    // It changes a number and opens nothing, so the claim is enough.
    let desk = caller.admin_by_claims().await;
    let hidden = hidden_notification_types(true);
    let read = tokio::try_join!(
        async { newest(&cx.db, id, &hidden).await.map_err(UnreadError::from) },
        async { unread(&cx.db, id, &hidden).await.map_err(UnreadError::from) },
        conversation_unread(cx, None, id, desk),
    );
    let (notifications, unread, convo_unread) = read.map_err(|error| unhandled(&error, request))?;
    Ok(Bell {
        me,
        notifications,
        unread,
        convo_unread,
    })
}

async fn newest(db: &Db, me: Uuid, hidden: &[&str]) -> Result<Vec<Notice>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT id, type, title, body, "actorName", "conversationId", "listingId", url, read, "createdAt" FROM public.own_notices($1, $2)"#,
    )
    .bind(me)
    .bind(hidden)
    .fetch_all(db)
    .await?)
}

/// With the filter of the list: a number for rows nobody can open could never be cleared.
async fn unread(db: &Db, me: Uuid, hidden: &[&str]) -> Result<i64, DbError> {
    Ok(
        sqlx::query_scalar("SELECT public.own_unread_notices($1, $2)")
            .bind(me)
            .bind(hidden)
            .fetch_one(db)
            .await?,
    )
}

/// What a DELETE is about.
pub(super) enum Target {
    All,
    /// None where the address is no text.
    One(Option<String>),
}

/// `DELETE /api/notifications` and `DELETE /api/notifications/{id}`: 204 also when there was nothing to delete, so that nobody learns which
/// ids exist.
pub(super) async fn remove(cx: Cx, auth: &Auth, request: Parts, target: Target) -> Response {
    let Some(caller) = caller(&cx, auth, &request) else {
        return ApiError::auth_required().into_response();
    };
    let mut answer = match delete(&cx.db, &caller, &request, target).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(refusal) => refusal.into_response(),
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

async fn delete(db: &Db, caller: &Caller, request: &Parts, target: Target) -> Result<(), ApiError> {
    let me = person(caller).await.ok_or(ApiError::auth_required())?;
    let me = account(me, request)?;
    // ⛔ First: a tab that still shows one account must not delete the notices of the one the browser changed to.
    if acting_account_mismatch(&request.headers, Some(me)) {
        return Err(ApiError::new(
            code!("account_changed"),
            StatusCode::CONFLICT,
        ));
    }
    let one = match target {
        Target::All => None,
        Target::One(id) => Some(id.ok_or(ApiError::bad_request())?),
    };
    // No id has a NUL in it, and Postgres takes no text that does.
    if one.as_ref().is_some_and(|id| id.contains('\0')) {
        return Ok(());
    }
    // It goes on if the visitor leaves.
    let own = db.clone();
    let deleted = db.run_to_end(async move { delete_rows(&own, me, one).await });
    deleted.await.map_err(|error| unhandled(&error, request))
}

/// Never a record row: it says that a person was already asked, and nobody is asked twice.
async fn delete_rows(db: &Db, me: Uuid, one: Option<String>) -> Result<(), DbError> {
    let query = match one {
        None => sqlx::query(
            r#"DELETE FROM "Notification" WHERE "recipientId" = $1 AND type <> ALL($2)"#,
        )
        .bind(me)
        .bind(RECORD_ONLY_NOTIFICATION_TYPES),
        Some(id) => sqlx::query(
            r#"DELETE FROM "Notification" WHERE "recipientId" = $1 AND type <> ALL($2) AND id = $3"#,
        )
        .bind(me)
        .bind(RECORD_ONLY_NOTIFICATION_TYPES)
        .bind(id),
    };
    query.execute(db.one_write()).await?;
    Ok(())
}

/// Who asks. None without a sign-in service: then nobody is signed in, as `getCurrentProfileId()` never throws.
fn caller(cx: &Cx, auth: &Auth, request: &Parts) -> Option<Caller> {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        let path = request.uri.path();
        tracing::error!(path, "no sign-in with these settings");
        return None;
    };
    let visitor = request.extensions.get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    Some(Caller::new(cx, http, &request.headers, visitor))
}

async fn person(caller: &Caller) -> Option<&str> {
    caller.profile_id().await.filter(|id| !id.is_empty())
}

/// A `sub` that is no uuid is a failure, as in TypeScript.
fn account(me: &str, request: &Parts) -> Result<Uuid, ApiError> {
    Uuid::try_parse(me).map_err(|error| unhandled(&error, request))
}

fn unhandled(error: &dyn Display, request: &Parts) -> ApiError {
    let (path, method) = (request.uri.path(), &request.method);
    tracing::error!(%error, op = "route.unhandled", path, method = Method::as_str(method));
    ApiError::internal()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "notifications_tests.rs"]
mod tests;
