//! `src/app/api/upload/video/sign/route.ts`; unit `area:upload#1`, note `area-upload-1.md`.
//!
//! The first of three steps of a video: an address where the browser itself uploads the clip. What the files under `/api/upload` share stands
//! here as well.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::enforcement_machine::blocks_posting;
use eno_core::{
    cx::{Cx, Error},
    supabase_admin::{LISTING_VIDEOS_BUCKET, admin_storage},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{DbTime, cuid};
use eno_guard::{
    ApiError, ClientIp, Json, Limit, RateLimiter, enforce, error_text, exports, read_json_within,
};
use eno_session::admin::{Caller, put_set_cookies};
use eno_trust::{
    enforcement::get_enforcement,
    media::{VIDEO_MAX_BYTES, video_ext},
    video_owner::record_video_owner,
};
use js_compat::value::{to_number, to_text, truthy};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

const PATH: &str = "/api/upload/video/sign";
/// Strict: each address lets its holder put 50 MB into a public bucket.
pub(super) const LIMIT: Limit = Limit {
    bucket: "upload-video-sign",
    max: 30,
    window_sec: 3600,
    strict: true,
};
/// The largest body that is read.
const MAX_JSON: usize = 10 * 1024 * 1024;

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let post = async move |State(cx): State<Cx>, request: Request| {
        let own = cx.clone();
        // No limit at the door: an account that is held must read that, and not that it asked too often.
        let work = async move |me, request| {
            sign(&own, me, request).await.unwrap_or_else(|error| {
                tracing::error!(%error, "[POST /api/upload/video/sign]");
                error_text(StatusCode::INTERNAL_SERVER_ERROR, "sign_failed")
            })
        };
        door.person(&cx, None, request, work).await
    };
    Router::new().route(PATH, exports().post(post).done())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Signed {
    path: String,
    token: String,
    /// For the apps, which have no storage client of their own.
    signed_url: String,
}

async fn sign(cx: &Cx, me: String, request: Request) -> Result<Response, Error> {
    let (state, _) = get_enforcement(&cx.db, account(&me)?).await?;
    if blocks_posting(state) {
        return Ok(error_text(StatusCode::FORBIDDEN, "account_restricted"));
    }
    if !cx.db.check(&LIMIT, &me).await.allowed {
        return Ok(error_text(StatusCode::TOO_MANY_REQUESTS, "rate_limited"));
    }
    let body = body(request).await;
    let kind = text(body.get("type"));
    let size = to_number(body.get("size"));
    let Some(ext) = video_ext(&kind) else {
        return Ok(error_text(StatusCode::UNSUPPORTED_MEDIA_TYPE, "bad_type"));
    };
    // Not a number is in no range.
    if !(size > 0.0 && size <= VIDEO_MAX_BYTES as f64) {
        return Ok(error_text(StatusCode::PAYLOAD_TOO_LARGE, "too_large"));
    }
    let path = fresh_name(ext);
    let videos = admin_storage(cx.storage.as_ref())?.bucket(LISTING_VIDEOS_BUCKET);
    let signed = videos.signed_upload_url(&path).await?;
    // Without it the next two steps refuse the clip, and the visitor starts again.
    if let Err(error) = record_video_owner(cx, &path, &me).await {
        tracing::error!(op = "video.recordOwner", %error, "an upload without its owner");
    }
    let answer = Signed {
        path,
        token: signed.token,
        signed_url: signed.signed_url,
    };
    Ok(Json(answer).into_response())
}

// ── For all four files ──

/// `route({ auth: 'userId', rateLimit })`: who asks, and then the limit.
#[derive(Default)]
pub(super) struct Door {
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
}

impl Door {
    /// None without a sign-in service: then nobody is signed in.
    pub(super) fn caller(&self, cx: &Cx, request: &Request) -> Option<Caller> {
        let Ok(Some(http)) = self.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
            tracing::error!("no sign-in with these settings");
            return None;
        };
        let visitor = request.extensions().get::<ClientIp>();
        let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        // No sign-in record here: until sign-in moves, only Next writes it.
        Some(Caller::new(cx, http, request.headers(), visitor))
    }

    /// `work` gets the caller's id, which is the key of every limit here.
    pub(super) async fn person<F>(
        &self,
        cx: &Cx,
        limit: Option<&Limit>,
        request: Request,
        work: impl FnOnce(String, Request) -> F,
    ) -> Response
    where
        F: Future<Output = Response>,
    {
        let caller = self.caller(cx, &request);
        let answer = match (profile_id(caller.as_ref()).await, limit) {
            (None, _) => ApiError::auth_required().into_response(),
            (Some(me), None) => work(me, request).await,
            (Some(me), Some(limit)) => match enforce(&cx.db, limit, &me).await {
                Ok(()) => work(me, request).await,
                Err(refused) => refused.into_response(),
            },
        };
        finished(caller.as_ref(), answer)
    }
}

/// `getCurrentProfileId()`, and an empty one is nobody.
pub(super) async fn profile_id(caller: Option<&Caller>) -> Option<String> {
    let id = caller?.profile_id().await?;
    (!id.is_empty()).then(|| id.to_owned())
}

/// The answer with the caller's cookies.
pub(super) fn finished(caller: Option<&Caller>, mut answer: Response) -> Response {
    if let Some(caller) = caller {
        put_set_cookies(caller, answer.headers_mut());
    }
    answer
}

fn account(me: &str) -> Result<Uuid, Error> {
    Uuid::parse_str(me).map_err(|_| Error::Other("a session that names no account".to_owned()))
}

/// `req.json().catch(() => ({}))`: a body that is none counts as an empty one, whatever is wrong with it. A bare `null` too.
pub(super) async fn body(request: Request) -> Value {
    let body = read_json_within(request, MAX_JSON).await;
    body.unwrap_or_else(|_| json!({}))
}

/// `String(value || '')`
pub(super) fn text(value: Option<&Value>) -> String {
    let value = value.filter(|value| truthy(Some(value)));
    value.map_or_else(String::new, |value| to_text(Some(value)))
}

/// `<ms>-<six of a-z0-9>.<ext>`: the names [`eno_trust::media::is_video_path`] knows.
pub(super) fn fresh_name(ext: &str) -> String {
    format!("{}-{}.{ext}", DbTime::now().millis(), random(6))
}

/// `Math.random().toString(36).slice(2, 2 + n)` for up to eight: the last eight characters of an id are random.
pub(super) fn random(n: usize) -> String {
    let id = cuid();
    id.get(id.len().saturating_sub(n)..)
        .unwrap_or(&id)
        .to_owned()
}
