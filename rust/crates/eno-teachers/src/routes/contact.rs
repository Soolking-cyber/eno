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
use eno_db::{DbError, DbTime, cuid, sqlx};
use eno_guard::{ApiError, Limit, code, exports};
use eno_session::admin::Profile;
use serde::Serialize;

use super::video::{
    Door, Refusal, asked_thread, not_found, not_stored, refuse_blocked, refuse_suspended,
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
pub(super) async fn shared_thread(
    cx: &Cx,
    me: &Profile,
    uri: &Uri,
) -> Result<TeacherThread, Refusal> {
    let thread = asked_thread(cx, uri).await?;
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
        return Err(forbidden(code!("share_required")).into());
    }
    // ⛔ A block closes a share made before it too.
    refuse_blocked(cx, thread.recruiter_user_id, thread.teacher_user_id).await?;
    Ok(thread)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Contact {
    phone: Option<String>,
    email: Option<String>,
    has_cv: bool,
}

#[derive(sqlx::FromRow, Default)]
#[sqlx(rename_all = "camelCase")]
struct Private {
    phone: Option<String>,
    email: Option<String>,
    cv_path: Option<String>,
}

async fn contact(cx: Cx, me: Profile, request: Request) -> Result<Response, Refusal> {
    let thread = shared_thread(&cx, &me, request.uri()).await?;
    let private: Option<Private> = sqlx::query_as(
        r#"SELECT "phone", "email", "cvPath" FROM "TeacherPrivate" WHERE "teacherProfileId" = $1"#,
    )
    .bind(&thread.teacher_profile_id)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    let (own, listing) = (cx.clone(), thread.convo.listing_id);
    // The sign of a lead, once for each listing and viewer.
    let noted = cx.db.run_to_end(async move {
        sqlx::query(
            r#"INSERT INTO "ContactReveal" ("id", "listingId", "viewerId", "createdAt") VALUES ($1, $2, $3, $4)
               ON CONFLICT DO NOTHING"#,
        )
        .bind(cuid())
        .bind(listing)
        .bind(me.id.to_string())
        .bind(DbTime::now())
        .execute(own.db.one_write())
        .await
        .map_err(DbError::from)
    });
    noted.await?;
    let private = private.unwrap_or_default();
    let shown = Contact {
        // ⛔ Only if the share named it: a phone number added later is not handed to the schools of before.
        phone: private.phone.filter(|_| thread.phone_shared),
        email: private.email,
        has_cv: private.cv_path.is_some_and(|path| !path.is_empty()),
    };
    Ok(not_stored(StatusCode::OK, shown))
}
