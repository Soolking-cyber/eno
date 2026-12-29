//! `src/app/api/teachers/share/route.ts`; unit `area:teachers#2`, note `area-teachers-2.md`.
//!
//! `POST {conversationId, share, phone?, addPhone?}`: the teacher shows one school the email, the CV and perhaps the phone, or takes them
//! back.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::teachers_thread_lines::{
    TEACHER_SHARE_STOPPED_LINE, TEACHER_SHARED_LINE, TEACHER_SHARED_PHONE_LINE,
};
use eno_core::cx::Cx;
use eno_db::{DbError, DbTime, TxOptions, cuid, sqlx};
use eno_guard::{ApiError, Json, Limit, code, exports};
use eno_messages::messages::{SendError, SendOpts, insert_message, insert_message_with};
use eno_session::admin::Profile;
use serde::Serialize;
use serde_json::Value;
use sqlx::PgExecutor;

use super::{
    me::report,
    video::{
        Door, Refusal, body_or_null, conversation_id, not_found, refuse_blocked, refuse_suspended,
        thread_of,
    },
    video_request::for_send,
};

const SHARE: Limit = Limit {
    bucket: "teacher-share",
    max: 10,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/share");
    let post = door.profile(&SHARE, share);
    Router::new().route(door.path, exports().post(post).done())
}

/// The share as it now stands.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Standing {
    ok: bool,
    shared: bool,
    phone_shared: bool,
}

fn answer(shared: bool, phone_shared: bool) -> Response {
    let standing = Standing {
        ok: true,
        shared,
        phone_shared,
    };
    Json(standing).into_response()
}

async fn share(cx: Cx, me: Profile, request: Request) -> Result<Response, Refusal> {
    let body = body_or_null(request).await;
    let flag = |name: &str| body.get(name).and_then(Value::as_bool);
    // ⛔ Only `true` shares and only `false` stops: neither a missing field nor the text "false" hands anything over.
    let (id, Some(share)) = (conversation_id(&body), flag("share")) else {
        return Err(ApiError::bad_request().into());
    };
    if id.is_empty() {
        return Err(ApiError::bad_request().into());
    }
    let thread = thread_of(&cx, id).await?;
    let thread = thread
        .filter(|thread| thread.teacher_user_id == me.id)
        .ok_or(not_found())?;
    // Of taking it back too: that writes a line into the thread.
    refuse_suspended(&cx, me.id).await?;
    let convo = &thread.convo;
    if share {
        if !thread.profile_live {
            return Err(ApiError::new(code!("profile_hidden"), StatusCode::CONFLICT).into());
        }
        refuse_blocked(&cx, convo.buyer_profile_id, convo.seller_profile_id).await?;
        // ⛔ "Share my phone too" only adds to a share that stands: a page from before the stop must not bring everything back.
        if flag("addPhone") == Some(true) && !thread.share_on {
            return Ok(answer(false, false));
        }
    }
    // ⛔ The phone only when the button that was pressed named it, and there is one.
    let phone = share && flag("phone") == Some(true) && thread.has_phone;
    // The teacher's own switch, not what the school may see now: on a hidden profile that is nothing, and "stop" would do nothing.
    let adds_phone = thread.share_on && phone && !thread.phone_shared;
    if share == thread.share_on && !adds_phone {
        return Ok(answer(thread.share_on, thread.phone_shared));
    }
    let (own, convo) = (cx.clone(), for_send(convo));
    let now = DbTime::now();
    cx.db
        .run_to_end(async move {
            if share {
                let line = if phone {
                    TEACHER_SHARED_PHONE_LINE
                } else {
                    TEACHER_SHARED_LINE
                };
                // ⛔ The grant and its line, or neither.
                let id = convo.id.clone();
                let sent = insert_message_with::<SendError, _>(
                    &own,
                    TxOptions::default(),
                    &convo,
                    me.id,
                    line,
                    SendOpts::default(),
                    move |tx| Box::pin(async move { Ok(grant(&mut **tx, &id, now, phone).await?) }),
                );
                sent.await?;
            } else {
                // ⛔ First and on its own: a line that fails must not keep the contact open.
                revoke(own.db.one_write(), &convo.id, now).await?;
                let line = TEACHER_SHARE_STOPPED_LINE;
                let sent = insert_message(&own, &convo, me.id, line, SendOpts::default());
                if let Err(error) = sent.await {
                    report(&error, "teachers.contact_revoke_line");
                }
            }
            Ok(answer(share, phone))
        })
        .await
}

/// `phoneShared` in both halves: a share given again is what this press handed over, never what the row still says.
async fn grant(
    on: impl PgExecutor<'_>,
    conversation: &str,
    now: DbTime,
    phone: bool,
) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "TeacherContactShare" (id, "conversationId", "sharedAt", "revokedAt", "phoneShared") VALUES ($1, $2, $3, NULL, $4)
           ON CONFLICT ("conversationId") DO UPDATE SET "sharedAt" = $3, "revokedAt" = NULL, "phoneShared" = $4"#,
    )
    .bind(cuid())
    .bind(conversation)
    .bind(now)
    .bind(phone)
    .execute(on)
    .await?;
    Ok(())
}

async fn revoke(on: impl PgExecutor<'_>, conversation: &str, now: DbTime) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "TeacherContactShare" (id, "conversationId", "sharedAt", "revokedAt", "phoneShared") VALUES ($1, $2, $3, $3, false)
           ON CONFLICT ("conversationId") DO UPDATE SET "revokedAt" = $3"#,
    )
    .bind(cuid())
    .bind(conversation)
    .bind(now)
    .execute(on)
    .await?;
    Ok(())
}
