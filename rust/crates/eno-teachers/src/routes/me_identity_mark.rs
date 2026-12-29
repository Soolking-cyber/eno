//! `src/app/api/teachers/me/identity-mark/route.ts`; unit `area:teachers#1`, note `area-teachers-1.md`.
//!
//! `PUT {on: false}` hides the "Identity verified" mark, `PUT {on: true, base: {at, withdrawnAt}}` shows it again. ⛔ Hiding always succeeds
//! and is never limited.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{ApiError, Json, Limit, code, exports, read_json_within};
use eno_session::admin::Profile;
use regress::Regex;
use serde_json::Value;

use super::{
    me_cover::unexpected,
    me_cover_zalo::{MAX_BODY, may_switch, no_profile},
    video::{Door, Refusal},
};
use crate::publish::{MarkRequest, MarkSaved, SaveError, Stamps, save_teacher_identity_mark};

const SHOW: Limit = Limit {
    bucket: "teacher-identity-mark",
    max: 60,
    window_sec: 3600,
    strict: true,
};
/// In characters.
const MAX_STAMP: usize = 40;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/identity-mark");
    let put = door.profile(None, save);
    Router::new().route(door.path, exports().put(put).done())
}

/// `z.string().datetime({ offset: true })` of zod 4.6.7. `None` only if it does not compile, and a test says it does.
static INSTANT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let day = r"(?:(?:\d\d[2468][048]|\d\d[13579][26]|\d\d0[48]|[02468][048]00|[13579][26]00)-02-29|\d{4}-(?:(?:0[13578]|1[02])-(?:0[1-9]|[12]\d|3[01])|(?:0[469]|11)-(?:0[1-9]|[12]\d|30)|(?:02)-(?:0[1-9]|1\d|2[0-8])))";
    let time = r"(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d+)?(?:Z|([+-](?:[01]\d|2[0-3]):[0-5]\d))";
    Regex::new(&format!("^{day}T(?:{time})$")).ok()
});

/// Outer `None`: no stamp.
fn stamp(value: Option<&Value>) -> Option<Option<String>> {
    match value? {
        Value::Null => Some(None),
        Value::String(text) => {
            let is_one = text.chars().count() <= MAX_STAMP
                && INSTANT.as_ref().is_some_and(|is| is.find(text).is_some());
            is_one.then(|| Some(text.clone()))
        }
        _ => None,
    }
}

/// `None`: the body is neither of the two shapes.
fn asked(body: &Value) -> Option<MarkRequest> {
    let on = body.get("on")?.as_bool()?;
    let base = if on {
        let base = body.get("base")?;
        Some(Stamps {
            at: stamp(base.get("at"))?,
            withdrawn_at: stamp(base.get("withdrawnAt"))?,
        })
    } else {
        None
    };
    Some(MarkRequest { on, base })
}

async fn save(cx: Cx, me: Profile, request: Request) -> Result<Response, Refusal> {
    let body = read_json_within(request, MAX_BODY).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
    let asked = asked(&body).ok_or(ApiError::bad_request())?;
    if asked.on {
        may_switch(&cx, &SHOW, me.id).await?;
    }
    let own = cx.clone();
    // The pages are refreshed after the commit, also when the visitor has left.
    cx.db
        .run_to_end(async move { answer(save_teacher_identity_mark(&own, me.id, asked).await) })
        .await
}

fn answer(done: Result<Option<MarkSaved>, SaveError>) -> Result<Response, Refusal> {
    match done {
        Ok(Some(saved)) => Ok(Json(saved).into_response()),
        Ok(None) => Err(no_profile().into()),
        Err(SaveError::IdentityMarkConflict) => {
            let code = code!("identity_mark_changed");
            Err(ApiError::new(code, StatusCode::CONFLICT).into())
        }
        Err(SaveError::Db(error)) => Err(error.into()),
        Err(other) => Err(unexpected(&other)),
    }
}

#[cfg(test)]
#[path = "me_identity_mark_tests.rs"]
mod tests;
