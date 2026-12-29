//! `src/app/api/teachers/me/search/route.ts`; unit `area:teachers#2`, note `area-teachers-2.md`.
//!
//! `PUT {hidden}`: "Hide my profile from search engines", saved by itself and not with the profile. ⛔ Hiding is never limited.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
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
use crate::search_visibility::set_teacher_search_hidden;

const SHOW: Limit = Limit {
    bucket: "teacher-search-visibility",
    max: 60,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/search");
    let put = door.profile(None, save);
    Router::new().route(door.path, exports().put(put).done())
}

async fn save(cx: Cx, me: Profile, request: Request) -> Result<Response, Refusal> {
    let body = read_json_within(request, JSON_BODY_CAP).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
    let hidden = body.get("hidden").and_then(Value::as_bool);
    let hidden = hidden.ok_or(ApiError::bad_request())?;
    if !hidden {
        spend(&cx, &SHOW, &me.id.to_string()).await?;
    }
    let saved = set_teacher_search_hidden(&cx, me.id, hidden).await?;
    let hidden = saved.ok_or(no_profile())?;
    Ok(Json(json!({ "hidden": hidden })).into_response())
}
