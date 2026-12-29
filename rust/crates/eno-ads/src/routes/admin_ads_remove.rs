//! `src/app/api/admin/ads/remove/route.ts`; unit `area:admin-ads#1`, note `area-admin-ads-1.md`.
//!
//! `POST {creativeId, reason}`: an admin takes an ad down for good, see [`remove_ad_creative`]. It answers what each of its runs did not use.
//!
//! Where it differs from TypeScript: a reason cut in the middle of an emoji ends in U+FFFD. There the database refuses the half and nothing is
//! removed.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ApiError, Json, code, exports, read_json_within};
use js_compat::text::{trim, utf16_truncate};
use serde_json::Value;

use crate::{
    admin::{Auth, RemoveAnswer, admins_only, remove_ad_creative, unhandled},
    serve::AdServe,
};

pub(crate) const PATH: &str = "/api/admin/ads/remove";
/// As much of a body as Next hands over: a longer one is no JSON. The route has no limit of its own.
const MAX_BODY: usize = 10 * 1024 * 1024;
/// In UTF-16 units. More is cut, not refused.
const LONGEST_REASON: usize = 300;

/// `serve`: the set of ads that the feed serves.
pub fn routes(serve: Arc<AdServe>) -> Router<Cx> {
    routes_for(move || serve.invalidate())
}

/// `cleared`: the ads that the server remembers are out of date.
pub(crate) fn routes_for(cleared: impl Fn() + Clone + Send + Sync + 'static) -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, request: Request| {
        admins_only(cx, &auth, PATH, request, move |cx, admin, request| {
            remove(cx, admin, request, cleared)
        })
        .await
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn remove(
    cx: Cx,
    admin: String,
    request: Request,
    cleared: impl FnOnce() + Send + 'static,
) -> Result<Response, ApiError> {
    // A body that is no JSON is read as null, which names no creative.
    let body = read_json_within(request, MAX_BODY)
        .await
        .unwrap_or_default();
    let text = |name: &str| body.get(name).and_then(Value::as_str).unwrap_or_default();
    let creative_id = text("creativeId");
    if !is_id(creative_id) {
        return Err(ApiError::bad_request());
    }
    let reason = utf16_truncate(trim(text("reason")), LONGEST_REASON);
    if reason.is_empty() {
        return Err(ApiError::new(
            code!("reason_required"),
            StatusCode::BAD_REQUEST,
        ));
    }
    let removed = remove_ad_creative(&cx, creative_id, &admin, &reason, DbTime::now(), cleared)
        .await
        .map_err(|error| unhandled(PATH, &error))?
        .ok_or_else(|| ApiError::new(code!("not_found"), StatusCode::NOT_FOUND))?;
    let answer = RemoveAnswer {
        ok: true,
        already_removed: removed.already_removed,
        refunds: removed.refunds,
    };
    Ok(Json(answer).into_response())
}

/// `/^[A-Za-z0-9_-]{1,64}$/`
fn is_id(id: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    (1..=64).contains(&id.len()) && id.bytes().all(known)
}
