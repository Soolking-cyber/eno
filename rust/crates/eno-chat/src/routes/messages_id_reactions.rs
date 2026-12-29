//! `src/app/api/messages/[id]/reactions/route.ts`; unit `area:messages#1`, note `area-messages-1.md`.
//!
//! One person's reaction to one message: the same emoji again takes it back, another one replaces it.
//!
//! ⛔ A message that is missing, taken back or of somebody else's thread gets one and the same answer, or a stranger could test ids.
//! Whether the caller has hidden the thread does not matter: hiding is no leaving.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::{
    cx::{Cx, Error},
    review_seat_listings::{SeatOpts, review_seat_meets_teacher},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError, DbTime, cuid};
use eno_guard::{
    ApiError, ClientIp, JSON_BODY_CAP, Json, Limit, code, enforce, exports, read_json_within,
};
use eno_session::admin::{Caller, PhoneCredit, put_set_cookies};
use eno_trust::{
    reactions::is_reaction_emoji, trust::record_phone_verified, user_blocks::is_blocked_between,
};
use js_compat::order::{Collation, LocaleOrder};
use serde::Serialize;
use uuid::Uuid;

use super::conversations_id_offer::Refusal;

/// Generous: somebody who catches up on a thread taps a dozen in a few seconds.
const LIMIT: Limit = Limit {
    bucket: "message-react",
    max: 240,
    window_sec: 3600,
    strict: false,
};
const FORBIDDEN: ApiError = ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN);
const BLOCKED: ApiError = ApiError::new(code!("blocked"), StatusCode::FORBIDDEN);

pub(super) type SignIn = OnceLock<Result<Option<SupabaseHttp>, String>>;

pub fn routes() -> Router<Cx> {
    let sign_in = Arc::new(SignIn::new());
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        // `createSupabaseServer()` throws.
        let Some(session) = session(&cx, &sign_in, &request) else {
            return ApiError::internal().into_response();
        };
        let session = session.with_credit(Arc::new(Credit(cx.db.clone())));
        let path = request.uri().path().to_owned();
        let done = answer(&cx, &session, id, request).await;
        finish(&session, &path, done)
    };
    let route = exports().post(post).done();
    Router::new().route("/api/messages/{id}/reactions", route)
}

pub(super) fn session(cx: &Cx, sign_in: &SignIn, request: &Request) -> Option<Caller> {
    let Ok(Some(http)) = sign_in.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        let path = request.uri().path();
        tracing::error!(path, "no sign-in with these settings");
        return None;
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    Some(Caller::new(cx, http, request.headers(), visitor))
}

/// The answer with the cookies of the session. An error nobody expected is logged, and the visitor reads `internal_error`.
pub(super) fn finish<T: Serialize>(
    session: &Caller,
    path: &str,
    done: Result<T, Refusal>,
) -> Response {
    let mut answer = match done {
        Ok(body) => Json(body).into_response(),
        Err(refusal) => {
            if let Refusal::Failed(error) = &refusal {
                tracing::error!(%error, op = "route.unhandled", path, method = "POST");
            }
            ApiError::from(refusal).into_response()
        }
    };
    put_set_cookies(session, answer.headers_mut());
    answer
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

async fn answer(
    cx: &Cx,
    session: &Caller,
    id: String,
    request: Request,
) -> Result<Reactions, Refusal> {
    let profile = session.profile().await.map_err(Refusal::Failed)?;
    let me = profile.ok_or(ApiError::auth_required())?;
    enforce(&cx.db, &LIMIT, &me.id.to_string()).await?;
    let body = read_json_within(request, JSON_BODY_CAP).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
    let emoji = body.get("emoji").and_then(|emoji| emoji.as_str());
    // ⛔ The other person sees it: only the exact characters of the list.
    let emoji = emoji.filter(|emoji| is_reaction_emoji(emoji));
    let emoji = emoji.ok_or(ApiError::bad_request())?.to_owned();
    // PostgreSQL takes no NUL in a text, so no message has such an id.
    if id.contains('\0') {
        return Err(FORBIDDEN.into());
    }
    let (cx, db) = (cx.clone(), &cx.db);
    db.run_to_end(async move { react(&cx, me.id, me.email.as_deref(), id, emoji).await })
        .await
}

async fn react(
    cx: &Cx,
    me: Uuid,
    email: Option<&str>,
    message: String,
    emoji: String,
) -> Result<Reactions, Refusal> {
    let people: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        r#"SELECT c."buyerProfileId", c."sellerProfileId" FROM "Message" m JOIN "Conversation" c ON c.id = m."conversationId"
            WHERE m.id = $1 AND m."deletedAt" IS NULL"#,
    )
    .bind(&message)
    .fetch_optional(&cx.db)
    .await?;
    let taking_part = |(buyer, seller): &(Uuid, Option<Uuid>)| *buyer == me || *seller == Some(me);
    let (buyer, seller) = people.filter(taking_part).ok_or(FORBIDDEN)?;
    let blocked = is_blocked_between(cx, Some(buyer), seller).await?;
    // ⛔ An emoji on a teacher's message touches the teacher as an answer does.
    let other = if buyer == me { seller } else { Some(buyer) };
    let opts = SeatOpts {
        actor_email: Some(email),
        ..SeatOpts::default()
    };
    let meets_teacher = review_seat_meets_teacher(&cx.db, me, other, opts).await?;
    // Only a new reaction is refused: to take one's own back is always possible.
    let refused = if blocked {
        Some(BLOCKED)
    } else {
        meets_teacher.then_some(FORBIDDEN)
    };

    let of = message.clone();
    let done = cx.db.transaction(move |tx| {
        Box::pin(async move {
            // ⚠️ It changes nothing and is no idle statement: it locks the row, so that the message is not taken back before the commit. A
            // read would lock nothing, and the reaction would come back to light under a message that is gone.
            let alive = sqlx::query(
                r#"UPDATE "Message" SET "deletedAt" = NULL WHERE id = $1 AND "deletedAt" IS NULL"#,
            );
            let alive = alive.bind(&message).execute(&mut **tx).await?;
            if alive.rows_affected() != 1 {
                return Err(FORBIDDEN.into());
            }
            let same = sqlx::query(
                r#"DELETE FROM "MessageReaction" WHERE "messageId" = $1 AND "profileId" = $2 AND emoji = $3"#,
            );
            let same = same.bind(&message).bind(me).bind(&emoji);
            if same.execute(&mut **tx).await?.rows_affected() > 0 {
                return Ok(());
            }
            if let Some(refusal) = refused {
                return Err(refusal.into());
            }
            // One reaction of one person to one message.
            sqlx::query(r#"DELETE FROM "MessageReaction" WHERE "messageId" = $1 AND "profileId" = $2"#)
                .bind(&message)
                .bind(me)
                .execute(&mut **tx)
                .await?;
            sqlx::query(
                r#"INSERT INTO "MessageReaction" (id, "messageId", "profileId", emoji, "createdAt") VALUES ($1, $2, $3, $4, $5)"#,
            )
            .bind(cuid())
            .bind(&message)
            .bind(me)
            .bind(&emoji)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
            Ok(())
        })
    });
    match done.await {
        // The caller's own other tap has just inserted the same one. The transaction is rolled back.
        Err(Refusal::Failed(Error::Db(error))) if error.sqlstate().as_deref() == Some("23505") => {}
        done => done?,
    }
    let reactions = read_reactions(&cx.db, &of, me).await?;
    Ok(Reactions { reactions })
}

#[derive(Debug, Serialize)]
struct Reactions {
    reactions: Vec<Reaction>,
}

/// One emoji under a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct Reaction {
    pub emoji: String,
    pub count: i64,
    /// Whether the viewer is among them.
    pub mine: bool,
}

/// Most used first; equal counts in the order of `localeCompare`, so that they never change places.
async fn read_reactions(db: &Db, message: &str, viewer: Uuid) -> Result<Vec<Reaction>, DbError> {
    let mut found: Vec<Reaction> = sqlx::query_as(
        r#"SELECT emoji, count(*) AS count, bool_or("profileId" = $2) AS mine FROM "MessageReaction" WHERE "messageId" = $1
            GROUP BY emoji ORDER BY count(*) DESC, emoji COLLATE "C""#,
    )
    .bind(message)
    .bind(viewer)
    .fetch_all(db)
    .await?;
    if let Some(order) = LocaleOrder::new(Collation::Default) {
        found.sort_by(|a, b| {
            let by_count = b.count.cmp(&a.count);
            by_count.then_with(|| order.compare(&a.emoji, &b.emoji))
        });
    }
    Ok(found)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "messages_id_reactions_tests.rs"]
pub(super) mod tests;
