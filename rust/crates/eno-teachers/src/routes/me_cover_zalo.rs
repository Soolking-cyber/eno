//! `src/app/api/teachers/me/cover-zalo/route.ts`; unit `area:teachers#1`, note `area-teachers-1.md`.
//!
//! The teacher's own "Zalo for urgent cover". `GET`: the number, the notice and every school that saw it. `PUT`: on or off.
//! ⛔ Switching off is never limited: a withdrawal must always go through.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::Request, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_guard::{ApiError, ClientIp, Limit, RateLimiter, code, exports, read_json_within};
use serde_json::Value;
use uuid::Uuid;

use super::{
    dm_quota::visitor,
    video::{Door, Me, Refusal, not_stored},
};
use crate::zalo::{CoverZaloState, SaveZaloError, read_cover_zalo, save_cover_zalo};

const READ: Limit = Limit {
    bucket: "teacher-cover-zalo-read",
    max: 120,
    window_sec: 3600,
    strict: false,
};
const SWITCH_ON: Limit = Limit {
    bucket: "teacher-cover-zalo",
    max: 60,
    window_sec: 3600,
    strict: true,
};
/// `JSON_BODY_CAP`
pub(super) const MAX_BODY: usize = 64 * 1024;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/cover-zalo");
    let (get, put) = (door.profile(&READ, read), door.profile(None, save));
    Router::new().route(door.path, exports().get(get).put(put).done())
}

/// The GET alone: the switch stays with Next.
pub fn reads() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/cover-zalo");
    let get = door.profile(&READ, read);
    Router::new().route(door.path, exports().get(get).done())
}

pub(super) fn no_profile() -> ApiError {
    ApiError::new(code!("teacher_profile_missing"), StatusCode::NOT_FOUND)
}

fn answer(state: CoverZaloState) -> Result<Response, Refusal> {
    if !state.has_profile {
        return Err(no_profile().into());
    }
    Ok(not_stored(StatusCode::OK, state))
}

async fn read(cx: Cx, me: Me, _: Request) -> Result<Response, Refusal> {
    answer(read_cover_zalo(&cx.db, me.own()).await?)
}

/// `z.string().max(most)`, which counts characters.
fn text_within(value: Option<&Value>, most: usize) -> bool {
    let text = value.and_then(Value::as_str);
    text.is_some_and(|text| text.chars().count() <= most)
}

/// `.nullable()` too: the key must be there.
fn text_or_null(value: Option<&Value>, most: usize) -> bool {
    value.is_some_and(Value::is_null) || text_within(value, most)
}

/// Whether to switch on. `None`: the body is neither of the two shapes.
fn asked(body: &Value) -> Option<bool> {
    let on = body.get("on")?.as_bool()?;
    let whole = || {
        let base = body.get("base")?;
        let fits = text_within(body.get("zalo"), 32)
            && text_within(body.get("zaloNotice"), 32)
            && text_or_null(base.get("profile"), 64)
            && text_or_null(base.get("at"), 40)
            && text_or_null(base.get("withdrawnAt"), 40);
        fits.then_some(())
    };
    (!on || whole().is_some()).then_some(on)
}

/// The limit of a switch that counts only one of its two ways.
pub(super) async fn may_switch(cx: &Cx, limit: &Limit, me: Uuid) -> Result<(), ApiError> {
    // ⚠️ Unlike a declared limit, this one does not say when to come back, and holds in development too.
    if cx.db.check(limit, &me.to_string()).await.allowed {
        Ok(())
    } else {
        Err(ApiError::new(
            code!("rate_limited"),
            StatusCode::TOO_MANY_REQUESTS,
        ))
    }
}

async fn save(cx: Cx, me: Me, request: Request) -> Result<Response, Refusal> {
    let ClientIp(ip) = visitor(&request);
    let body = read_json_within(request, MAX_BODY).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
    if asked(&body).ok_or(ApiError::bad_request())? {
        may_switch(&cx, &SWITCH_ON, me.id).await?;
    }
    let saved = save_cover_zalo(&cx.db, me.own(), &body, Some(&ip)).await;
    answer(saved.map_err(|error| {
        let (code, status) = match error {
            SaveZaloError::NoticeChanged => (code!("zalo_notice_changed"), StatusCode::CONFLICT),
            SaveZaloError::Changed => (code!("zalo_changed"), StatusCode::CONFLICT),
            SaveZaloError::CoverOff => (code!("cover_off"), StatusCode::BAD_REQUEST),
            SaveZaloError::InvalidZalo => (code!("zalo_invalid"), StatusCode::BAD_REQUEST),
            SaveZaloError::Db(error) => return Refusal::from(error),
        };
        ApiError::new(code, status).into()
    })?)
}

#[cfg(test)]
#[path = "me_cover_zalo_tests.rs"]
mod tests;
