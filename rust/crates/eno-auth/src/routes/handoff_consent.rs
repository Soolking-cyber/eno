//! `src/app/api/auth/handoff/consent/route.ts`; unit `area:auth#1`, note `area-auth-1.md`.
//!
//! `POST {nonce, agreed}`: the browser that signed in at Google says whether its visitor began this, and gets the pair to show.
//!
//! ⛔ The nonce stands in addresses, so it proves nothing. The secret of the cookie does, which only `/auth/callback` sets, in the browser
//! that signed in: never take it from the body. Otherwise somebody who sends another person into a hand-off of theirs gets the pair, and
//! with it the account.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_core::cx::Cx;
use eno_guard::{
    BodyFault, JSON_BODY_CAP, Limit, RateLimiter, bare_500, exports, read_json_within,
};
use serde_json::{Value, json};

use super::handoff_claim::{cookie, foreign, never_kept, thrown, visitor};
use crate::{
    handoff::{Handoff, browser_cookie_name, is_nonce},
    native_auth::to_its_end,
};

const LIMIT: Limit = Limit {
    bucket: "handoff-consent",
    max: 30,
    window_sec: 600,
    strict: false,
};

pub fn routes() -> Router<Cx> {
    // A visitor who says no and closes the page has still said no.
    let post = async |State(cx): State<Cx>, request: Request| {
        let db = cx.db.clone();
        to_its_end(&db, async move { consent(&cx, request).await }).await
    };
    Router::new().route("/api/auth/handoff/consent", exports().post(post).done())
}

async fn consent(cx: &Cx, request: Request) -> Response {
    let headers = request.headers().clone();
    if let Some(refusal) = foreign(&cx.config, &headers, None) {
        return refusal;
    }
    let ip = visitor(&request);
    let body = match read_json_within(request, JSON_BODY_CAP).await {
        Ok(Value::Null) => return bare_500(),
        Ok(body) => body,
        Err(BodyFault::TooLarge) => return too_large(),
        Err(_) => return refused(StatusCode::BAD_REQUEST),
    };
    let nonce = body.get("nonce").and_then(Value::as_str);
    let Some(nonce) = nonce.filter(|nonce| is_nonce(nonce)) else {
        return refused(StatusCode::BAD_REQUEST);
    };
    let gone = |status| never_kept(status, json!({ "ok": false, "reason": "gone" }));
    let secret = cookie(&headers, &browser_cookie_name(nonce));
    let Some(secret) = secret.filter(|secret| is_nonce(secret)) else {
        return gone(StatusCode::FORBIDDEN);
    };
    // Last: who has the nonce alone may not use up the limit of somebody else.
    if !cx.db.check(&LIMIT, &ip).await.allowed {
        return refused(StatusCode::TOO_MANY_REQUESTS);
    }
    let handoff = Handoff::new(cx.db.clone(), &cx.config);
    if body.get("agreed") != Some(&Value::Bool(true)) {
        return match handoff.void(nonce, &secret).await {
            Ok(()) => never_kept(StatusCode::OK, json!({ "ok": true, "voided": true })),
            Err(error) => thrown("handoff/consent", &error),
        };
    }
    // ⚠️ The pair goes to this browser, this once, and nowhere else: no address, no log.
    match handoff.consent(nonce, &secret).await {
        Ok(Some(pair)) => never_kept(StatusCode::OK, json!({ "ok": true, "pair": pair })),
        Ok(None) => gone(StatusCode::OK),
        Err(error) => thrown("handoff/consent", &error),
    }
}

fn refused(status: StatusCode) -> Response {
    never_kept(status, json!({ "ok": false }))
}

/// `payload_too_large`, kept by no cache.
pub(super) fn too_large() -> Response {
    let body = json!({ "error": "payload_too_large" });
    never_kept(StatusCode::PAYLOAD_TOO_LARGE, body)
}
