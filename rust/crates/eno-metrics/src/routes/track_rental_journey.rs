//! `src/app/api/track/rental-journey/route.ts`; unit `area:track#1`, note `area-track-1.md`.
//!
//! The rental-journey event beacon. Always a bodyless 204. Nothing is written unless `OUTCOME_SESSIONS` and `RENTAL_JOURNEY_EVENTS`
//! are both `1`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use eno_base::{bot_ua::is_bot_request, consent_value::server_consent};
use eno_core::cx::Cx;
use eno_db::{DbError, Window};
use eno_guard::{ClientIp, exports};
use eno_listings::rental_journey_capture::{Gate, handle_journey_beacon};
use serde_json::Value;

use crate::routes::track_outcome::{
    Bot, Who, is_object, now_ms, origin_allowed, read_body, with_cookies,
};

pub fn routes<W: Who>(who: W) -> Router<Cx> {
    router(who, is_bot_request)
}

pub(super) fn router<W: Who>(who: W, bot: Bot) -> Router<Cx> {
    let post = move |State(cx): State<Cx>,
                     Extension(ClientIp(ip)): Extension<ClientIp>,
                     request: Request| {
        post_journey(who.clone(), bot, cx, ip.to_string(), request)
    };
    Router::new().route("/api/track/rental-journey", exports().post(post).done())
}

async fn post_journey<W: Who>(who: W, bot: Bot, cx: Cx, ip: String, request: Request) -> Response {
    let on = |flag| cx.config.get(flag) == Some("1");
    if !on("OUTCOME_SESSIONS") || !on("RENTAL_JOURNEY_EVENTS") {
        return StatusCode::NO_CONTENT.into_response();
    }
    let headers = request.headers().clone();
    if !origin_allowed(&headers) {
        return StatusCode::NO_CONTENT.into_response();
    }
    let body = match read_body(request).await {
        Ok(body) => body,
        Err(status) => return status.into_response(),
    };
    if !is_object(&body) {
        return StatusCode::NO_CONTENT.into_response();
    }
    let db = cx.db.clone();
    let work = record(who, bot, cx, ip, headers, body);
    // A beacon's sender has often left by now; the work is finished all the same.
    let cookies = db.run_to_end(work).await.unwrap_or_else(|error| {
        tracing::error!("[rental-journey-beacon] {error}");
        Vec::new()
    });
    with_cookies(StatusCode::NO_CONTENT, cookies)
}

async fn record<W: Who>(
    who: W,
    bot: Bot,
    cx: Cx,
    ip: String,
    headers: HeaderMap,
    body: Value,
) -> Result<Vec<HeaderValue>, DbError> {
    let limit = cx
        .db
        .rate_limit("track-rental-journey", &ip, 60, Window::minutes(1))
        .await;
    if !limit.success {
        return Ok(Vec::new());
    }
    let consent = server_consent(&headers, now_ms()).a;
    let bot = bot(&headers);
    // Read for every body, a bad one too, as TypeScript does.
    let staff = who.admin_by_claims(&cx, &headers).await;
    let gate = Gate {
        consent,
        bot,
        staff: staff.value,
    };
    if let Err(error) = handle_journey_beacon(&cx.db, &body, gate, now_ms()).await {
        tracing::error!("[rental-journey-beacon] {error}");
    }
    Ok(staff.cookies)
}
