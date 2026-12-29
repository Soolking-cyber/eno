//! `src/app/api/teachers/me/photo-check/route.ts`; unit `area:teachers#2`, note `area-teachers-2.md`.
//!
//! `POST {url}`: the form asks at once whether a photo shows the teacher's face. The save asks again, so whoever skips this call skips
//! nothing.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_ai::gemini::GeminiClients;
use eno_base::log::log_warn;
use eno_core::cx::Cx;
use eno_guard::{ApiError, Json, Limit, RateLimiter, code, exports};
use eno_session::admin::Profile;
use eno_trust::image_owner::image_owner;
use serde_json::{Map, Value, json};

use super::{
    me::visitor,
    video::{Door, Refusal, body_or_null},
};
use crate::{
    photo_check::Pixels,
    photo_verdict::{
        PhotoBudget, PhotoResult, record_photo_refusal, teacher_photo_key, teacher_photo_verdict,
    },
};

const HOUR: Limit = Limit {
    bucket: "teacher-photo-check",
    max: 30,
    window_sec: 3600,
    strict: true,
};
const DAY: Limit = Limit {
    bucket: "teacher-photo-check-day",
    max: 100,
    window_sec: 86_400,
    strict: true,
};
/// A school's network fits in it.
const IP: Limit = Limit {
    bucket: "teacher-photo-check-ip",
    max: 200,
    window_sec: 86_400,
    strict: true,
};

struct Desk<P> {
    /// The photo process (package P1). ⚠️ Nothing in the workspace implements it yet, so the server hands it in.
    pixels: P,
    clients: Arc<GeminiClients>,
}

/// `clients` are the process's.
pub fn routes(pixels: impl Pixels + Send + 'static, clients: Arc<GeminiClients>) -> Router<Cx> {
    let door = Door::new("/api/teachers/me/photo-check");
    let desk = Arc::new(Desk { pixels, clients });
    let post = door.profile(None, move |cx, me, request| {
        check(cx, me, request, Arc::clone(&desk))
    });
    Router::new().route(door.path, exports().post(post).done())
}

async fn check<P: Pixels + Send + 'static>(
    cx: Cx,
    me: Profile,
    request: Request,
    desk: Arc<Desk<P>>,
) -> Result<Response, Refusal> {
    let ip = visitor(&request);
    let body = body_or_null(request).await;
    let refuse = |status| ApiError::new(code!("photo_check_invalid"), status);
    let url = body.get("url").and_then(Value::as_str);
    let url = url.unwrap_or_default().to_owned();
    let key = teacher_photo_key(&cx, &url).ok_or(refuse(StatusCode::BAD_REQUEST))?;
    // ⛔ Only a photo this account uploaded in the last seven days, or the one of the account.
    let own = image_owner(&cx, &url).await == Some(me.id.to_string());
    if !own && me.avatar_url.as_ref() != Some(&url) {
        return Err(refuse(StatusCode::FORBIDDEN).into());
    }
    let account = me.id.to_string();
    // ⛔ One after the other: a refused try counts too.
    for (limit, who) in [(&HOUR, &*account), (&DAY, &*account), (&IP, &*ip.0)] {
        if !cx.db.check(limit, who).await.allowed {
            let code = code!("photo_check_rate");
            return Err(ApiError::new(code, StatusCode::TOO_MANY_REQUESTS).into());
        }
    }
    let own = cx.clone();
    // A check that is paid for ends, and is remembered, also when the visitor has left.
    cx.db
        .run_to_end(async move {
            let ai = desk.clients.get_gemini_vertex();
            let budget = PhotoBudget::Check;
            let verdict = teacher_photo_verdict(&own, ai, &desk.pixels, me.id, &url, budget).await;
            let verdict = verdict.map_err(|unavailable| {
                let why = Map::from_iter([("why".to_owned(), unavailable.why.into())]);
                log_warn("[teacher-photo] check unavailable", why);
                let code = code!("photo_check_unavailable");
                ApiError::new(code, StatusCode::SERVICE_UNAVAILABLE)
            })?;
            let answer = match verdict {
                PhotoResult::Off => json!({ "checked": false }),
                PhotoResult::Ok { .. } => json!({ "checked": true, "ok": true }),
                PhotoResult::Refused(reason) => {
                    // What the admins need to say "this photo is fine".
                    record_photo_refusal(&own.db, me.id, &key, reason).await;
                    json!({ "checked": true, "ok": false, "reason": reason.as_str() })
                }
            };
            Ok(Json(answer).into_response())
        })
        .await
}
