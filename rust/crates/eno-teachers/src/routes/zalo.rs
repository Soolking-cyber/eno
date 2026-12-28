//! `src/app/api/teachers/zalo/route.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.
//!
//! "Urgent cover? Show Zalo" on a teacher's profile. `GET ?listingId=`: whether to draw the button and what a tap would do, never the
//! number. `POST {listingId}`: the number. ⛔ One answer for every no about the teacher and for an account that may not ask: it must not
//! tell which.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::Request, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ApiError, ClientIp, Limit, RateLimiter, code, exports, read_json_within};
use js_compat::text::{trim, utf16_truncate};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::video::{Door, Refusal, asked_for, not_stored};
use crate::zalo::{
    RevealResult, RevealSlots, ZaloReason, ZaloStanding, reveal_zalo, zalo_standing,
};

const STANDING: Limit = Limit {
    bucket: "teacher-zalo-standing",
    max: 600,
    window_sec: 3600,
    strict: false,
};
const REVEAL: Limit = Limit {
    bucket: "teacher-zalo-reveal",
    max: 30,
    window_sec: 3600,
    strict: true,
};
const REVEAL_IP: Limit = Limit {
    bucket: "teacher-zalo-reveal-ip",
    max: 60,
    window_sec: 3600,
    strict: true,
};
/// `JSON_BODY_CAP`
const MAX_BODY: usize = 64 * 1024;
/// The address is cut at so many UTF-16 units; a body may hold so many characters, as zod counts them.
const MAX_ID: usize = 64;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/zalo");
    // One for the process: this runs once.
    let slots = RevealSlots::default();
    let get = door.user(&STANDING, standing);
    let post = door.user(&REVEAL, move |cx, me, request| {
        reveal(cx, slots.clone(), me, request)
    });
    Router::new().route(door.path, exports().get(get).post(post).done())
}

fn listing_id(text: &str) -> String {
    utf16_truncate(trim(text), MAX_ID)
}

fn visitor(request: &Request) -> ClientIp {
    let ip = request.extensions().get::<ClientIp>().cloned();
    ip.unwrap_or_else(|| ClientIp("anon".into()))
}

async fn standing(cx: Cx, me: Uuid, request: Request) -> Result<Response, Refusal> {
    let listing = listing_id(&asked_for(request.uri(), "listingId"));
    // Postgres holds no NUL (DECISIONS-2 27).
    if listing.is_empty() || listing.contains('\0') {
        return Err(ApiError::bad_request().into());
    }
    let ClientIp(ip) = visitor(&request);
    let standing = zalo_standing(&cx, me, &listing, Some(&ip), DbTime::now()).await?;
    Ok(not_stored(StatusCode::OK, standing))
}

#[derive(Serialize)]
struct Shown {
    zalo: String,
    href: String,
    standing: ZaloStanding,
}

#[derive(Serialize)]
struct NotShown {
    error: ZaloReason,
    standing: ZaloStanding,
}

async fn reveal(
    cx: Cx,
    slots: RevealSlots,
    me: Uuid,
    request: Request,
) -> Result<Response, Refusal> {
    let ClientIp(ip) = visitor(&request);
    let body = read_json_within(request, MAX_BODY).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
    // Measured before the spaces go.
    let asked = body.get("listingId").and_then(Value::as_str);
    let asked = asked.filter(|id| (1..=MAX_ID).contains(&id.chars().count()));
    let listing = listing_id(asked.ok_or(ApiError::bad_request())?);
    if listing.contains('\0') {
        return Err(ApiError::bad_request().into());
    }
    // ⚠️ Unlike the limit before it, this one does not say when to come back, and holds in development too.
    if !cx.db.check(&REVEAL_IP, &ip).await.allowed {
        return Err(ApiError::new(code!("rate_limited"), StatusCode::TOO_MANY_REQUESTS).into());
    }
    let shown = reveal_zalo(&cx, &slots, me, &listing, Some(&ip), DbTime::now()).await?;
    Ok(match shown {
        None => not_stored(StatusCode::NOT_FOUND, json!({ "error": "not_available" })),
        Some(RevealResult::Refused {
            reason: reason @ ZaloReason::Busy,
            ..
        }) => not_stored(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": reason })),
        Some(RevealResult::Refused {
            reason, standing, ..
        }) => not_stored(
            StatusCode::FORBIDDEN,
            NotShown {
                error: reason,
                standing,
            },
        ),
        Some(RevealResult::Ok {
            zalo,
            href,
            standing,
            ..
        }) => {
            let shown = Shown {
                zalo,
                href,
                standing,
            };
            not_stored(StatusCode::OK, shown)
        }
    })
}
