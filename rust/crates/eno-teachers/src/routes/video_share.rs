//! `src/app/api/teachers/video-share/route.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.
//!
//! `POST {conversationId, share}`: the teacher sends the intro video to one school, or takes it back. ⛔ A grant of its own: it opens
//! neither the phone nor the CV. `GET ?conversationId=`: how it stands, for the two of the thread.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::{
    log::{ErrorInfo, log_error},
    teachers_thread_lines::{TEACHER_VIDEO_SENT_LINE, TEACHER_VIDEO_STOPPED_LINE},
};
use eno_core::cx::Cx;
use eno_db::{DbError, DbTime, TxOptions, cuid, sqlx};
use eno_guard::{ApiError, Json, Limit, code, exports};
use eno_messages::messages::{SendError, SendOpts, insert_message, insert_message_with};
use serde::Serialize;
use serde_json::{Map, Value};
use sqlx::PgExecutor;

use super::{
    video::{
        Door, Me, Refusal, asked_thread, body_or_null, conversation_id, not_found, not_stored,
        refuse_blocked, refuse_suspended, thread_of,
    },
    video_request::for_send,
};

const SHARE: Limit = Limit {
    bucket: "teacher-video-share",
    max: 20,
    window_sec: 3600,
    strict: true,
};
const STATE: Limit = Limit {
    bucket: "teacher-video-state",
    max: 120,
    window_sec: 3600,
    strict: false,
};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/video-share");
    let (get, post) = (door.profile(&STATE, state), door.profile(&SHARE, share));
    Router::new().route(door.path, exports().get(get).post(post).done())
}

/// The GET alone: a video is sent and stopped by Next.
pub fn reads() -> Router<Cx> {
    let door = Door::new("/api/teachers/video-share");
    let get = door.profile(&STATE, state);
    Router::new().route(door.path, exports().get(get).done())
}

#[derive(Serialize)]
struct Shared {
    ok: bool,
    shared: bool,
}

fn answer(shared: bool) -> Response {
    Json(Shared { ok: true, shared }).into_response()
}

async fn share(cx: Cx, me: Me, request: Request) -> Result<Response, Refusal> {
    let body = body_or_null(request).await;
    // ⛔ Only `true` sends and only `false` stops: neither a missing field nor the text "false" hands anything over.
    let share = body.get("share").and_then(Value::as_bool);
    let (id, Some(share)) = (conversation_id(&body), share) else {
        return Err(ApiError::bad_request().into());
    };
    if id.is_empty() {
        return Err(ApiError::bad_request().into());
    }
    let thread = thread_of(&cx, me.own(), id).await?;
    let thread = thread
        .filter(|thread| thread.teacher_user_id == me.id)
        .ok_or(not_found())?;
    let convo = &thread.convo;
    // ⛔ Taking the video back is never refused.
    if share {
        refuse_suspended(&cx, me.id).await?;
        if !thread.profile_live {
            return Err(ApiError::new(code!("profile_hidden"), StatusCode::CONFLICT).into());
        }
        if !thread.video.available {
            return Err(ApiError::new(code!("video_missing"), StatusCode::NOT_FOUND).into());
        }
        refuse_blocked(&cx, convo.buyer_profile_id, convo.seller_profile_id).await?;
    }
    // The teacher's own switch, not what the school may see now: on a hidden profile that is nothing, and "stop" would do nothing.
    if share == thread.video.share_on {
        return Ok(answer(share));
    }
    let (own, convo) = (cx.clone(), for_send(convo));
    let now = DbTime::now();
    cx.db
        .run_to_end(async move {
            if share {
                // ⛔ The grant and its line, or neither.
                let id = convo.id.clone();
                let sent = insert_message_with::<SendError, _>(
                    &own,
                    TxOptions::default(),
                    &convo,
                    me.id,
                    TEACHER_VIDEO_SENT_LINE,
                    SendOpts::default(),
                    move |tx| Box::pin(async move { Ok(grant(&mut **tx, &id, now).await?) }),
                );
                sent.await?;
            } else {
                // ⛔ First and on its own: a line that fails must not keep the video open.
                revoke(own.db.one_write(), &convo.id, now).await?;
                let line = TEACHER_VIDEO_STOPPED_LINE;
                let sent = insert_message(&own, &convo, me.id, line, SendOpts::default());
                if let Err(error) = sent.await {
                    untold(&error);
                }
            }
            Ok(answer(share))
        })
        .await
}

fn untold(error: &SendError) {
    let error = ErrorInfo {
        name: Some("Error".to_owned()),
        message: error.to_string(),
        stack: None,
    };
    let op = Value::from("teachers.video_stop_line");
    log_error(error, Map::from_iter([("op".to_owned(), op)]));
}

async fn grant(on: impl PgExecutor<'_>, conversation: &str, now: DbTime) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "TeacherVideoShare" (id, "conversationId", "sharedAt", "revokedAt") VALUES ($1, $2, $3, NULL)
           ON CONFLICT ("conversationId") DO UPDATE SET "sharedAt" = $3, "revokedAt" = NULL"#,
    )
    .bind(cuid())
    .bind(conversation)
    .bind(now)
    .execute(on)
    .await?;
    Ok(())
}

async fn revoke(on: impl PgExecutor<'_>, conversation: &str, now: DbTime) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "TeacherVideoShare" (id, "conversationId", "revokedAt") VALUES ($1, $2, $3)
           ON CONFLICT ("conversationId") DO UPDATE SET "revokedAt" = $3"#,
    )
    .bind(cuid())
    .bind(conversation)
    .bind(now)
    .execute(on)
    .await?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Standing {
    available: bool,
    share_on: bool,
    shared: bool,
    requested: bool,
    ask_again: bool,
}

async fn state(cx: Cx, me: Me, request: Request) -> Result<Response, Refusal> {
    let thread = asked_thread(&cx, me.own(), request.uri()).await?;
    let thread = thread
        .filter(|thread| [thread.teacher_user_id, thread.recruiter_user_id].contains(&me.id))
        .ok_or(not_found())?;
    // ⛔ A block tells the school nothing. The teacher still sees the own share, to take it back.
    if thread.recruiter_user_id == me.id {
        refuse_blocked(&cx, thread.recruiter_user_id, thread.teacher_user_id).await?;
    }
    let video = thread.video;
    let standing = Standing {
        available: video.available,
        share_on: video.share_on,
        shared: video.shared,
        requested: video.requested,
        ask_again: video.ask_again,
    };
    Ok(not_stored(StatusCode::OK, standing))
}
