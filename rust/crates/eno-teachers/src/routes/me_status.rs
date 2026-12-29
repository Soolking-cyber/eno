//! `src/app/api/teachers/me/status/route.ts`; unit `area:teachers#2`, note `area-teachers-2.md`.
//!
//! `PATCH {status}`: shows or hides the teacher's own profile.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::review_seat_accounts::is_review_seat_email;
use eno_core::cx::Cx;
use eno_guard::{ApiError, Json, Limit, code, exports};
use eno_session::admin::Profile;
use serde_json::{Value, json};

use super::{
    me::{no_profile, refused, unexpected},
    video::{Door, Refusal, body_or_null},
};
use crate::publish::{SaveError, TeacherStatus, set_teacher_status};

const STATUS: Limit = Limit {
    bucket: "teacher-status",
    max: 60,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/status");
    let patch = door.profile(&STATUS, set);
    Router::new().route(door.path, exports().patch(patch).done())
}

async fn set(cx: Cx, me: Profile, request: Request) -> Result<Response, Refusal> {
    let body = body_or_null(request).await;
    let (status, said) = match body.get("status").and_then(Value::as_str) {
        Some("live") => (TeacherStatus::Live, "live"),
        Some("hidden") => (TeacherStatus::Hidden, "hidden"),
        _ => return Err(ApiError::bad_request().into()),
    };
    // ⛔ A review seat's profile is never shown; hiding is never refused.
    if status == TeacherStatus::Live && is_review_seat_email(me.email.as_deref()) {
        return Err(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN).into());
    }
    let own = cx.clone();
    // The pages are refreshed after the commit, also when the visitor has left.
    cx.db
        .run_to_end(async move {
            match set_teacher_status(&own, me.id, status).await {
                Ok(true) => Ok(Json(json!({ "ok": true, "status": said })).into_response()),
                Ok(false) => Err(no_profile().into()),
                // ⚠️ 403 for every code, and no word on the field, unlike the save.
                Err(SaveError::Blocked(why)) => {
                    let body = json!({ "error": why.code.as_str() });
                    Ok(refused(StatusCode::FORBIDDEN, &body))
                }
                // Neither a job nor cover lessons to be found for: the switch alone does not show it again.
                Err(SaveError::NoGoal) => {
                    let body = json!({ "error": "no_teaching_goal" });
                    Ok(refused(StatusCode::CONFLICT, &body))
                }
                Err(other) => Err(unexpected(other)),
            }
        })
        .await
}
