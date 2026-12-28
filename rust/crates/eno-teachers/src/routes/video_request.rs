//! `src/app/api/teachers/video-request/route.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.
//!
//! `POST {conversationId}`: a school asks a teacher for the private intro video. A line in the thread and a ring; it opens nothing.

#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::{
    review_seat_accounts::is_review_seat_email, teachers_thread_lines::TEACHER_VIDEO_ASK_LINE,
};
use eno_core::cx::Cx;
use eno_db::{DbError, DbTime, Tx, TxOptions, cuid, sqlx};
use eno_guard::{ApiError, Json, Limit, code, exports};
use eno_messages::messages::{ConvoForSend, SendOpts, insert_message_with};
use eno_session::admin::Profile;
use serde::Serialize;

use super::video::{
    Door, Refusal, body_or_null, conversation_id, not_found, refuse_blocked, refuse_suspended,
    thread_of,
};
use crate::{
    dm_quota::{self, GuardedSend, TeacherGuard, may_write_to_teacher, send_to_teacher_guarded},
    notify::notify_teacher_of_message,
    share::ThreadConvo,
};

const ASK: Limit = Limit {
    bucket: "teacher-video-request",
    max: 10,
    window_sec: 3600,
    strict: true,
};
const AFTER_ANSWER: Duration = Duration::from_secs(15);

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/video-request");
    let post = door.profile(&ASK, ask);
    Router::new().route(door.path, exports().post(post).done())
}

#[derive(Serialize)]
struct Asked {
    ok: bool,
    requested: bool,
    shared: bool,
}

fn answer(requested: bool, shared: bool) -> Response {
    let asked = Asked {
        ok: true,
        requested,
        shared,
    };
    Json(asked).into_response()
}

/// The thread as a message to it needs it.
pub(super) fn for_send(convo: &ThreadConvo) -> ConvoForSend {
    ConvoForSend {
        id: convo.id.clone(),
        buyer_profile_id: convo.buyer_profile_id,
        seller_profile_id: Some(convo.seller_profile_id),
        listing_id: Some(convo.listing_id.clone()),
        visa_application_id: None,
    }
}

async fn ask(cx: Cx, me: Profile, request: Request) -> Result<Response, Refusal> {
    let body = body_or_null(request).await;
    let id = conversation_id(&body);
    if id.is_empty() {
        return Err(ApiError::bad_request().into());
    }
    let thread = thread_of(&cx, id).await?;
    let thread = thread
        .filter(|thread| thread.recruiter_user_id == me.id)
        .ok_or(not_found())?;
    refuse_suspended(&cx, me.id).await?;
    refuse_blocked(&cx, thread.recruiter_user_id, thread.teacher_user_id).await?;
    // ⛔ The account a store's reviewer signs in with never writes to a teacher.
    if is_review_seat_email(me.email.as_deref()) {
        return Err(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN).into());
    }
    let video = thread.video;
    if !video.available {
        return Err(ApiError::new(code!("video_not_on_request"), StatusCode::CONFLICT).into());
    }
    if video.shared {
        return Ok(answer(false, true));
    }
    if video.requested && !video.ask_again {
        return Ok(answer(true, false));
    }
    let teacher = thread.convo.seller_profile_id;
    let awaiting = ApiError::new(
        code!("teacher_awaiting_reply"),
        StatusCode::TOO_MANY_REQUESTS,
    );
    // ⛔ The question is a message too, so "two until the teacher answers" holds for it.
    if !may_write_to_teacher(&cx.db, &thread.convo.id, me.id, Some(teacher)).await? {
        return Err(awaiting.into());
    }
    let own = cx.clone();
    // The line, the row and the ring come about also when the visitor leaves.
    cx.db
        .run_to_end(async move {
            if !send(&own, &thread.convo).await? {
                return Err(awaiting.into());
            }
            let (cx, convo) = (own.clone(), thread.convo);
            own.db
                .spawn_tracked("teachers.video_request.ring", AFTER_ANSWER, async move {
                    let listing = Some(convo.listing_id.as_str());
                    notify_teacher_of_message(&cx, thread.teacher_user_id, &convo.id, listing)
                        .await;
                });
            Ok(answer(true, false))
        })
        .await
}

/// ⛔ The line and the request in one transaction, the guard first: never a request the teacher was not told of. `false`: the guard refused,
/// and nothing was written.
pub(super) async fn send(cx: &Cx, convo: &ThreadConvo) -> Result<bool, Refusal> {
    let guarded = dm_quota::TeacherThread {
        conversation_id: convo.id.clone(),
        guard: Some(TeacherGuard {
            buyer: convo.buyer_profile_id,
            teacher: convo.seller_profile_id,
            repeat_of: None,
        }),
    };
    let (to, now) = (for_send(convo), DbTime::now());
    let sent = send_to_teacher_guarded(guarded, |thread| async move {
        insert_message_with::<GuardedSend, _>(
            cx,
            TxOptions::default(),
            &to,
            to.buyer_profile_id,
            TEACHER_VIDEO_ASK_LINE,
            SendOpts::default(),
            move |tx| {
                Box::pin(async move {
                    thread.hold(tx).await?;
                    Ok(note_request(tx, &thread.conversation_id, now).await?)
                })
            },
        )
        .await
    });
    Ok(sent.await?.is_ok())
}

async fn note_request(tx: &mut Tx<'_>, conversation: &str, now: DbTime) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "TeacherVideoShare" (id, "conversationId", "requestedAt") VALUES ($1, $2, $3)
           ON CONFLICT ("conversationId") DO UPDATE SET "requestedAt" = $3"#,
    )
    .bind(cuid())
    .bind(conversation)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
