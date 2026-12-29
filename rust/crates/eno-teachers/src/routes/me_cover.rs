//! `src/app/api/teachers/me/cover/route.ts`; unit `area:teachers#1`, note `area-teachers-1.md`.
//!
//! `PATCH {coverOpen, coverSlots, coverRateVnd, coverConsent, coverBase, coverNotice}`: the teacher's free periods for cover lessons, without
//! the rest of the profile.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::publish_guard::PublishBlocked;
use eno_core::cx::{Cx, Error};
use eno_guard::{ApiError, Json, Limit, exports, read_json_within};
use eno_session::admin::Profile;
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    me_cover_zalo::no_profile,
    video::{Door, Refusal},
};
use crate::publish::{CoverSaved, SaveError, is_legacy_cover_body, save_teacher_cover};

const COVER: Limit = Limit {
    bucket: "teacher-cover",
    max: 60,
    window_sec: 3600,
    strict: true,
};
/// TypeScript names none (DECISIONS-2 25).
const MAX_BODY: usize = 10 * 1024 * 1024;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/cover");
    let patch = door.profile(&COVER, save);
    Router::new().route(door.path, exports().patch(patch).done())
}

#[derive(Serialize)]
struct Saved {
    ok: bool,
    #[serde(flatten)]
    saved: CoverSaved,
}

async fn save(cx: Cx, me: Profile, request: Request) -> Result<Response, Refusal> {
    let body = read_json_within(request, MAX_BODY).await;
    let body = body.map_err(|_| ApiError::bad_request())?;
    // ⛔ A page from before the redesign: switching on would publish places the teacher never saw. Switching off is never refused.
    if is_legacy_cover_body(&body) && body.get("coverOpen") == Some(&Value::Bool(true)) {
        let changed = json!({ "error": "profile_changed" });
        return Ok((StatusCode::CONFLICT, Json(changed)).into_response());
    }
    let own = cx.clone();
    // The pages are refreshed after the commit, also when the visitor has left.
    cx.db
        .run_to_end(async move { answer(save_teacher_cover(&own, me.id, &body).await) })
        .await
}

/// What the form reads, or an error nobody expected.
fn answer(done: Result<Option<CoverSaved>, SaveError>) -> Result<Response, Refusal> {
    let error = match done {
        Ok(Some(saved)) => return Ok(Json(Saved { ok: true, saved }).into_response()),
        Ok(None) => return Err(no_profile().into()),
        Err(error) => error,
    };
    let (status, body) = match error {
        SaveError::Validation(fields) => (
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid_teacher_profile", "fields": fields }),
        ),
        SaveError::CoverConflict => (StatusCode::CONFLICT, json!({ "error": "cover_changed" })),
        SaveError::NoticeChanged(notice) => (
            StatusCode::CONFLICT,
            json!({ "error": "notice_changed", "notice": notice }),
        ),
        SaveError::Blocked(PublishBlocked { code, detail }) => {
            let code = code.as_str();
            let status = if code.starts_with("identity_") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            };
            (status, json!({ "error": code, "detail": detail }))
        }
        SaveError::Db(error) => return Err(error.into()),
        other => return Err(unexpected(&other)),
    };
    Ok((status, Json(body)).into_response())
}

/// For the log.
pub(super) fn unexpected(error: &SaveError) -> Refusal {
    let text = match error {
        SaveError::Other(text) => text.clone(),
        other => format!("{other:?}"),
    };
    Error::Other(text).into()
}

#[cfg(test)]
#[path = "me_cover_tests.rs"]
pub(super) mod tests;
