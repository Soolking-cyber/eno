//! `src/app/api/teachers/me/job-dms/route.ts`; unit `area:teachers#2`, note `area-teachers-2.md`.
//!
//! The teacher's switch for job messages in the chat. `GET`: how it stands. `POST {on: true, notice}` and `POST {on: false}`. ⛔ Off always
//! succeeds and is never limited.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{ApiError, JSON_BODY_CAP, Json, Limit, code, exports, read_json_within};
use eno_session::admin::Profile;
use serde_json::{Value, json};

use super::{
    me::{no_profile, spend},
    video::{Door, Refusal},
};
use crate::job_dms_consent::{JobDmState, SetConsentError, read_job_dm_state, set_job_dm_consent};

const SWITCH_ON: Limit = Limit {
    bucket: "teacher-job-dms",
    max: 60,
    window_sec: 3600,
    strict: true,
};
/// In characters, as zod counts them.
const MAX_NOTICE: usize = 40;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/job-dms");
    let (get, post) = (door.profile(None, state), door.profile(None, switch));
    Router::new().route(door.path, exports().get(get).post(post).done())
}

/// Exactly these five, in this order.
fn answer(state: &JobDmState) -> Response {
    let state = json!({
        "on": state.on,
        "noticeVersion": state.notice_version,
        "current": state.current,
        "teacher": state.teacher,
        "paused": state.paused,
    });
    Json(state).into_response()
}

async fn state(cx: Cx, me: Profile, _: Request) -> Result<Response, Refusal> {
    Ok(answer(&read_job_dm_state(&cx.db, me.id).await?))
}

enum Switch<'a> {
    Off,
    /// With the version of the notice the page showed.
    On(&'a str),
}

/// `None`: the body has neither shape.
fn asked(body: &Value) -> Option<Switch<'_>> {
    if !body.get("on")?.as_bool()? {
        return Some(Switch::Off);
    }
    let notice = body.get("notice")?.as_str()?;
    (notice.chars().count() <= MAX_NOTICE).then_some(Switch::On(notice))
}

async fn switch(cx: Cx, me: Profile, request: Request) -> Result<Response, Refusal> {
    let body = read_json_within(request, JSON_BODY_CAP).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
    let notice = match asked(&body).ok_or(ApiError::bad_request())? {
        Switch::Off => None,
        Switch::On(notice) => {
            spend(&cx, &SWITCH_ON, &me.id.to_string()).await?;
            Some(notice.to_owned())
        }
    };
    let own = cx.clone();
    let saved = async move {
        set_job_dm_consent(&own.db, me.id, notice.is_some(), notice.as_deref()).await
    };
    match cx.db.run_to_end(saved).await {
        Ok(state) => Ok(answer(&state)),
        Err(SetConsentError::NoticeChanged) => {
            let body = json!({ "error": "notice_changed", "notice": "job_dms" });
            Ok((StatusCode::CONFLICT, Json(body)).into_response())
        }
        Err(SetConsentError::NoTeacherProfile) => Err(no_profile().into()),
        Err(SetConsentError::Db(error)) => Err(error.into()),
    }
}
