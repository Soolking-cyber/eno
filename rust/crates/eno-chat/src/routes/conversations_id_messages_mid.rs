//! `src/app/api/conversations/[id]/messages/[mid]/route.ts`; unit `area:conversations#2`, note `area-conversations-2.md`.
//!
//! The sender takes a text message back. ⛔ The row and its text stay, as evidence for a report about the chat; only `deletedAt` is set, and
//! whoever writes a message into an answer leaves the text out. An offer or a card is a step others wait for, so those stay.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt::Display,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Path, State},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_db::{Db, DbError, DbTime, Tx, sqlx};
use eno_guard::{ApiError, ClientIp, code, exports};
use eno_session::admin::{Caller, put_set_cookies};
use js_compat::text::utf16_truncate;
use uuid::Uuid;

/// The settings of the sign-in service, read at the first request.
pub(super) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

/// UTF-16 units of the line in the inbox.
const PREVIEW: usize = 140;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let delete = async move |State(cx): State<Cx>,
                             Path((id, mid)): Path<(String, String)>,
                             request: Parts| {
        let recall = async |me: String| {
            recall(&cx.db, &me, id, mid).await?;
            Ok(StatusCode::NO_CONTENT.into_response())
        };
        for_user(&cx, &auth, &request, recall).await
    };
    let route = exports().delete(delete).done();
    Router::new().route("/api/conversations/{id}/messages/{mid}", route)
}

/// Why there is no answer.
pub(super) enum Refusal {
    Said(ApiError),
    /// For the log; the caller reads `internal_error`.
    Failed(Box<dyn Display + Send>),
}

impl Refusal {
    pub(super) fn failed(error: impl Display + Send + 'static) -> Self {
        Self::Failed(Box::new(error))
    }

    /// No such row, or one the caller may not know of.
    pub(super) const fn not_found() -> Self {
        Self::Said(ApiError::new(code!("not_found"), StatusCode::NOT_FOUND))
    }

    pub(super) const fn forbidden() -> Self {
        Self::Said(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN))
    }
}

impl From<DbError> for Refusal {
    fn from(error: DbError) -> Self {
        Self::failed(error)
    }
}

impl From<sqlx::Error> for Refusal {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

/// [`for_user`], with the session for a function of the database, which looks it up again. A session to refresh, and work that fails, are
/// Next's: only for a read, which has changed nothing yet.
pub(super) async fn for_session(
    cx: &Cx,
    auth: &Auth,
    request: &Parts,
    to_next: fn() -> Response,
    work: impl AsyncFnOnce(String, Option<Uuid>) -> Result<Response, Refusal>,
) -> Response {
    if caller(cx, auth, request).is_some_and(|caller| caller.needs_a_refresh()) {
        return to_next();
    }
    let mut failed = false;
    let answer = done_for(cx, auth, request, async |caller, me| {
        let done = work(me.to_owned(), caller.session().await).await;
        failed = matches!(done, Err(Refusal::Failed(_)));
        done
    })
    .await;
    if failed { to_next() } else { answer }
}

/// `route({ auth: 'userId' })`: `work` gets the id of the account.
pub(super) async fn for_user(
    cx: &Cx,
    auth: &Auth,
    request: &Parts,
    work: impl AsyncFnOnce(String) -> Result<Response, Refusal>,
) -> Response {
    done_for(cx, auth, request, async |_, me| work(me.to_owned()).await).await
}

async fn done_for(
    cx: &Cx,
    auth: &Auth,
    request: &Parts,
    work: impl AsyncFnOnce(&Caller, &str) -> Result<Response, Refusal>,
) -> Response {
    let Some(caller) = caller(cx, auth, request) else {
        return ApiError::auth_required().into_response();
    };
    let done = match person(&caller).await {
        Some(me) => work(&caller, me).await,
        None => Err(Refusal::Said(ApiError::auth_required())),
    };
    let mut answer = done.unwrap_or_else(|refusal| match refusal {
        Refusal::Said(refusal) => refusal.into_response(),
        Refusal::Failed(error) => {
            unhandled(&error, request);
            ApiError::internal().into_response()
        }
    });
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

/// Who asks. None without a sign-in service: then nobody is signed in, as `getCurrentProfileId()` never throws.
pub(super) fn caller(cx: &Cx, auth: &Auth, request: &Parts) -> Option<Caller> {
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

pub(super) async fn person(caller: &Caller) -> Option<&str> {
    caller.profile_id().await.filter(|id| !id.is_empty())
}

pub(super) fn unhandled(error: &dyn Display, request: &Parts) {
    let (path, method) = (request.uri.path(), request.method.as_str());
    tracing::error!(%error, op = "route.unhandled", path, method);
}

/// One that is already taken back is a success: a second tap finds the work done.
async fn recall(db: &Db, me: &str, id: String, mid: String) -> Result<(), Refusal> {
    // No id has a NUL in it, and Postgres takes no text that does.
    if mid.contains('\0') {
        return Err(Refusal::not_found());
    }
    let message: Option<(String, Uuid, String)> = sqlx::query_as(
        r#"SELECT "conversationId", "senderProfileId", kind FROM "Message" WHERE id = $1"#,
    )
    .bind(&mid)
    .fetch_optional(db)
    .await?;
    let (_, sender, kind) = message
        .filter(|(conversation, ..)| *conversation == id)
        .ok_or(Refusal::not_found())?;
    if sender.to_string() != me {
        return Err(Refusal::forbidden());
    }
    if kind != "text" {
        let refusal = ApiError::new(code!("not_recallable"), StatusCode::CONFLICT);
        return Err(Refusal::Said(refusal));
    }
    db.transaction(move |tx| Box::pin(async move { take_back(tx, sender, &id, &mid).await }))
        .await
        .map_err(Refusal::from)
}

/// The unread counters are left alone: nothing says whether this message was among those they count.
async fn take_back(tx: &mut Tx<'_>, me: Uuid, id: &str, mid: &str) -> Result<(), DbError> {
    // Before the stamp: afterwards this message is not among the visible ones any more.
    let previewed = newest(tx, me, id)
        .await?
        .is_some_and(|(newest, _)| newest == mid);
    // Two at once: the second waits for the row here and then finds it stamped.
    let stamped = sqlx::query(
        r#"UPDATE "Message" SET "deletedAt" = $1 WHERE id = $2 AND "deletedAt" IS NULL"#,
    )
    .bind(DbTime::now())
    .bind(mid)
    .execute(&mut **tx)
    .await?;
    if stamped.rows_affected() != 1 {
        return Ok(());
    }
    // A reaction that comes now writes to the message's row first, so it was before the stamp or is refused.
    sqlx::query(r#"DELETE FROM "MessageReaction" WHERE "messageId" = $1"#)
        .bind(mid)
        .execute(&mut **tx)
        .await?;
    if !previewed {
        return Ok(());
    }
    // Before the message is read: one that is sent in between moves the time, and its own line stays.
    let at: Option<DbTime> =
        sqlx::query_scalar(r#"SELECT "lastMessageAt" FROM "Conversation" WHERE id = $1"#)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    // A card has no text of its own: the inbox then shows its general line.
    let line = newest(tx, me, id)
        .await?
        .map(|(_, body)| utf16_truncate(&body, PREVIEW))
        .filter(|line| !line.is_empty());
    // ⛔ Only the text. The time orders both inboxes, and turned back it could hide the thread again from who had deleted it.
    if let Some(at) = at {
        sqlx::query(
            r#"UPDATE "Conversation" SET "lastMessageText" = $1 WHERE id = $2 AND "lastMessageAt" = $3"#,
        )
        .bind(line)
        .bind(id)
        .bind(at)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Id and beginning of the newest message that is not taken back. `me` has written in the thread.
async fn newest(tx: &mut Tx<'_>, me: Uuid, id: &str) -> Result<Option<(String, String)>, DbError> {
    let newest = sqlx::query_as("SELECT id, line FROM public.newest_shown($1, $2)");
    Ok(newest.bind(me).bind(id).fetch_optional(&mut **tx).await?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "conversations_id_messages_mid_tests.rs"]
mod tests;
