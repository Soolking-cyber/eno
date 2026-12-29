//! `src/app/api/teachers/contact/route.ts`; unit `area:teachers#1`, note `area-teachers-1.md`.
//!
//! `GET ?conversationId=`: a school reads the phone and the email of a teacher who shares them with it.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::{StatusCode, Uri},
    response::Response,
};
use eno_base::review_seat_accounts::is_review_seat_email;
use eno_core::cx::Cx;
use eno_db::{DbError, cuid, sqlx};
use eno_guard::{ApiError, Limit, code, exports};
use serde::Serialize;

use super::video::{
    Door, Me, Refusal, asked_thread, not_found, not_stored, refuse_blocked, refuse_suspended,
};
use crate::share::TeacherThread;

const CONTACT: Limit = Limit {
    bucket: "teacher-contact",
    max: 60,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/contact");
    let get = door.profile(&CONTACT, contact);
    Router::new().route(door.path, exports().get(get).done())
}

/// The thread of `?conversationId=`, if its teacher shares the contact details with the school that asks, now.
pub(super) async fn shared_thread(cx: &Cx, me: &Me, uri: &Uri) -> Result<TeacherThread, Refusal> {
    let thread = asked_thread(cx, me.own(), uri).await?;
    let thread = thread
        .filter(|thread| thread.recruiter_user_id == me.id)
        .ok_or(not_found())?;
    let forbidden = |code| ApiError::new(code, StatusCode::FORBIDDEN);
    // ⛔ The account a store's reviewer signs in with is no school, also where a share was made before that rule.
    if is_review_seat_email(me.email.as_deref()) {
        return Err(forbidden(code!("forbidden")).into());
    }
    refuse_suspended(cx, me.id).await?;
    if !thread.shared {
        return Err(not_shared().into());
    }
    // ⛔ A block closes a share made before it too.
    refuse_blocked(cx, thread.recruiter_user_id, thread.teacher_user_id).await?;
    Ok(thread)
}

pub(super) fn not_shared() -> ApiError {
    ApiError::new(code!("share_required"), StatusCode::FORBIDDEN)
}

#[derive(sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Contact {
    phone: Option<String>,
    email: Option<String>,
    has_cv: bool,
}

async fn contact(cx: Cx, me: Me, request: Request) -> Result<Response, Refusal> {
    let thread = shared_thread(&cx, &me, request.uri()).await?;
    let own = cx.clone();
    // ⛔ The database looks at the share once more, gives the phone only where the share named it, and notes the lead in the same statement:
    // nobody reads the details without that line, nor after the teacher has taken them back.
    let shown = cx.db.run_to_end(async move {
        sqlx::query_as("SELECT phone, email, has_cv FROM public.teacher_contact($1, $2, $3, $4)")
            .bind(me.id)
            .bind(me.own().session)
            .bind(&thread.convo.id)
            .bind(cuid())
            .fetch_optional(own.db.one_write())
            .await
            .map_err(DbError::from)
    });
    let shown: Option<Contact> = shown.await?;
    Ok(not_stored(StatusCode::OK, shown.ok_or(not_shared())?))
}
