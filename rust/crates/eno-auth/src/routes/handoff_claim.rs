//! `src/app/api/auth/handoff/claim/route.ts`; unit `area:auth#1`, note `area-auth-1.md`.
//!
//! `POST`: the app asks this again and again while the visitor is in the browser. ⛔ It says how far the hand-off is and nothing else: only
//! `redeem`, which wants the pair from the browser's screen, gives the code. Never a GET: a link on another site sends the cookie with one.
//!
//! What the five routes of a hand-off share is here too.
#![warn(unused, clippy::all, clippy::todo)]

use std::{fmt::Display, sync::Arc};

use axum::{
    Router,
    extract::{Request, State},
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{CACHE_CONTROL, COOKIE, ORIGIN, PRAGMA},
    },
    response::{IntoResponse, Response},
};
use eno_core::cx::{Config, Cx};
use eno_guard::{ApiError, ClientIp, Json, bare_500, code, exports};
use js_compat::url::decode_component;
use serde_json::{Value, json};
use url::Url;

use crate::{
    handoff::{HANDOFF_COOKIE, HANDOFF_TTL_MS, Handoff, HandoffState, is_nonce},
    native_auth::keep_cookie,
};

/// Without `NEXT_PUBLIC_APP_URL`.
pub(super) const APP_URL: &str = "https://eno.vn";

pub fn routes() -> Router<Cx> {
    let post = async |State(cx): State<Cx>, request: Request| claim(&cx, request.headers()).await;
    Router::new().route("/api/auth/handoff/claim", exports().post(post).done())
}

async fn claim(cx: &Cx, headers: &HeaderMap) -> Response {
    if let Some(refusal) = foreign(&cx.config, headers, None) {
        return refusal;
    }
    // ⛔ Out of the cookie: it proves that this is the browser that began, which holds the verifier.
    let Some(nonce) = own_nonce(headers) else {
        return never_kept(StatusCode::OK, json!({ "state": "gone" }));
    };
    let state = Handoff::new(cx.db.clone(), &cx.config).state(&nonce).await;
    let state = match state {
        Ok(state) => state,
        Err(error) => return thrown("handoff/claim", &error),
    };
    let mut answer = never_kept(StatusCode::OK, json!({ "state": state }));
    // Each time anew: the visitor may be at Google for longer than the cookie lives.
    if !matches!(state, HandoffState::Gone | HandoffState::Void) {
        keep_nonce(&mut answer, &cx.config, &nonce);
    }
    answer
}

pub(super) fn is_production(config: &Config) -> bool {
    config.get("NODE_ENV") != Some("development")
}

/// The refusal of a request that does not come from a page of the site, or, where `also` is given, from that origin. One that names no
/// origin is refused too: every browser names it with a POST.
pub(super) fn foreign(
    config: &Config,
    headers: &HeaderMap,
    also: Option<&str>,
) -> Option<Response> {
    if !is_production(config) {
        return None;
    }
    let app = config.get("NEXT_PUBLIC_APP_URL").unwrap_or(APP_URL);
    let Ok(app) = Url::parse(app) else {
        return Some(thrown("handoff", &"NEXT_PUBLIC_APP_URL is no address"));
    };
    let app = app.origin().ascii_serialization();
    let from = |origin: &str| is_from(headers, origin);
    let ours = from(&app) || also.is_some_and(from);
    (!ours).then(|| ApiError::new(code!("bad_origin"), StatusCode::FORBIDDEN).into_response())
}

/// Whether `Origin` is there once and says exactly this.
pub(super) fn is_from(headers: &HeaderMap, origin: &str) -> bool {
    headers.get_all(ORIGIN).iter().eq([origin])
}

/// `(await cookies()).get(name)?.value` of Next: decoded; of two with one name the last one that can be decoded.
pub(super) fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let lines = headers.get_all(COOKIE).iter().rev();
    let mut lines = lines.map(|line| String::from_utf8_lossy(line.as_bytes()));
    lines.find_map(|line| {
        line.split(';').rev().find_map(|pair| {
            let pair = pair.trim_start_matches(' ');
            let (found, value) = pair.split_once('=').unwrap_or((pair, "true"));
            (found == name).then(|| decode_component(value)).flatten()
        })
    })
}

/// The hand-off this browser began.
pub(super) fn own_nonce(headers: &HeaderMap) -> Option<String> {
    cookie(headers, HANDOFF_COOKIE).filter(|nonce| is_nonce(nonce))
}

/// ⛔ httpOnly: whoever has it can end the hand-off in this browser.
pub(super) fn keep_nonce(answer: &mut Response, config: &Config, nonce: &str) {
    let secure = is_production(config);
    keep_cookie(answer, HANDOFF_COOKIE, nonce, HANDOFF_TTL_MS / 1000, secure);
}

/// An answer that no cache may hold, whatever it says.
pub(super) fn never_kept(status: StatusCode, body: Value) -> Response {
    let headers = [
        (
            CACHE_CONTROL,
            HeaderValue::from_static("no-store, no-cache, must-revalidate"),
        ),
        (PRAGMA, HeaderValue::from_static("no-cache")),
    ];
    (status, headers, Json(body)).into_response()
}

/// Next's bare 500 for an error nobody caught.
pub(super) fn thrown(what: &'static str, error: &dyn Display) -> Response {
    tracing::error!(op = "auth.unhandled", what, %error);
    bare_500()
}

/// The visitor's address as the guard found it: the key of a limit.
pub(super) fn visitor(request: &Request) -> Arc<str> {
    let ip = request.extensions().get::<ClientIp>();
    ip.map_or_else(|| "anon".into(), |ClientIp(ip)| Arc::clone(ip))
}

#[cfg(test)]
#[path = "handoff_routes_tests.rs"]
pub(crate) mod tests;
