//! `src/app/api/auth/handoff/redeem/route.ts`; unit `area:auth#1`, note `area-auth-1.md`.
//!
//! `POST {pair}`: the only route that gives Google's code, and it wants two things. The cookie proves that this is the browser that began,
//! the pair that its visitor sees the screen of the browser that signed in. ⛔ Somebody who sent another person into the hand-off has the
//! cookie and never the pair.
//!
//! After the check of the origin every refusal but the one of a large body is a 200 with a reason, for which the app has a text.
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
use js_compat::text::utf16_len;
use serde_json::{Value, json};

use super::{
    handoff_claim::{foreign, never_kept, own_nonce, thrown},
    handoff_consent::too_large,
};
use crate::{
    handoff::{Handoff, Redeem, nonce_hash},
    native_auth::to_its_end,
};

/// For each hand-off: behind one address of a phone network are thousands of people. What stops guessing is the count of the row.
const LIMIT: Limit = Limit {
    bucket: "handoff-redeem",
    max: 15,
    window_sec: 600,
    strict: false,
};
/// In UTF-16 units.
const LONGEST_PAIR: usize = 32;

pub fn routes() -> Router<Cx> {
    let post = async |State(cx): State<Cx>, request: Request| {
        let db = cx.db.clone();
        to_its_end(&db, async move { redeem(&cx, request).await }).await
    };
    Router::new().route("/api/auth/handoff/redeem", exports().post(post).done())
}

async fn redeem(cx: &Cx, request: Request) -> Response {
    if let Some(refusal) = foreign(&cx.config, request.headers(), None) {
        return refusal;
    }
    let Some(nonce) = own_nonce(request.headers()) else {
        return no("gone");
    };
    let body = match read_json_within(request, JSON_BODY_CAP).await {
        Ok(Value::Null) => return bare_500(),
        Ok(body) => body,
        Err(BodyFault::TooLarge) => return too_large(),
        Err(_) => return no("wrong"),
    };
    let pair = body.get("pair").and_then(Value::as_str);
    let Some(pair) = pair.filter(|pair| utf16_len(pair) <= LONGEST_PAIR) else {
        return no("wrong");
    };
    if !cx.db.check(&LIMIT, &nonce_hash(&nonce)).await.allowed {
        return no("exhausted");
    }
    let handoff = Handoff::new(cx.db.clone(), &cx.config);
    match handoff.redeem(&nonce, pair).await {
        Ok(Redeem::Code(code)) => never_kept(StatusCode::OK, json!({ "ok": true, "code": code })),
        Ok(Redeem::Wrong) => no("wrong"),
        Ok(Redeem::Exhausted) => no("exhausted"),
        Ok(Redeem::Expired) => no("expired"),
        Ok(Redeem::Gone) => no("gone"),
        Err(error) => thrown("handoff/redeem", &error),
    }
}

fn no(reason: &str) -> Response {
    never_kept(StatusCode::OK, json!({ "ok": false, "reason": reason }))
}
