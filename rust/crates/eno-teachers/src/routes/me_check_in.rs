//! `src/app/api/teachers/me/check-in/route.ts`; unit `area:teachers#1`, note `area-teachers-1.md`.
//!
//! The teacher's weekly check-in. `GET`: what the page shows. `POST`: "yes, I'm still available". Neither changes whether the profile shows.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{Json, Limit, error_text, exports};
use eno_session::admin::Profile;

use super::video::{Door, Refusal};
use crate::check_in::{CheckInError, check_in_view, confirm_teacher_check_in};

const CONFIRM: Limit = Limit {
    bucket: "teacher-check-in",
    max: 20,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/check-in");
    let (get, post) = (door.profile(None, view), door.profile(&CONFIRM, confirm));
    Router::new().route(door.path, exports().get(get).post(post).done())
}

async fn view(cx: Cx, me: Profile, _: Request) -> Result<Response, Refusal> {
    Ok(Json(check_in_view(&cx.db, me.id).await?).into_response())
}

async fn confirm(cx: Cx, me: Profile, _: Request) -> Result<Response, Refusal> {
    let done = confirm_teacher_check_in(&cx.db, me.id, DbTime::now()).await?;
    Ok(match done {
        Ok(confirmed) => Json(confirmed).into_response(),
        Err(why) => {
            let status = match why {
                CheckInError::Missing => StatusCode::NOT_FOUND,
                CheckInError::NotLive => StatusCode::CONFLICT,
            };
            // `teacher_profile_not_live` is none of the shared codes.
            error_text(status, why.as_str())
        }
    })
}
