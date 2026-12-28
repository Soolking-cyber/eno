//! `src/app/api/track/outcome/route.ts`; unit `area:track#1`, note `area-track-1.md`.
//!
//! The outcome-session beacon. Always a bodyless 204: analytics never shows an error. Same-origin only; consent is read from the server
//! cookie; crawlers and staff are skipped; `op: 'revoke'` deletes. Nothing is written unless `OUTCOME_SESSIONS` is `1`.
//!
//! What this file shares with the two other beacons of the unit (who is asking, origin, body) is here too.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{bot_ua::is_bot_request, consent_value::server_consent};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, Window};
use eno_guard::{BodyFault, ClientIp, exports, read_json_within};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    outcome_capture::{ActionKind, Gate, Owned, handle_beacon},
    signup_prompt_counter::same_origin,
};

/// `JSON_BODY_CAP` of `lib/api/body.ts`.
const BODY_CAP: usize = 64 * 1024;

/// An answer about the person behind a request, and the cookies to set with whatever is answered: asking may refresh or end a session.
#[derive(Debug, Default)]
pub struct Told<T> {
    pub value: T,
    pub cookies: Vec<HeaderValue>,
}

/// `getCurrentProfileId` and `isCurrentUserAdminByClaims` of `lib/admin.ts`, whose Rust twins do not take a request yet. Both answer
/// "nobody" and "no" where TypeScript catches an error.
pub trait Who: Clone + Send + Sync + 'static {
    fn profile_id(
        &self,
        cx: &Cx,
        headers: &HeaderMap,
    ) -> impl Future<Output = Told<Option<Uuid>>> + Send;

    fn admin_by_claims(
        &self,
        cx: &Cx,
        headers: &HeaderMap,
    ) -> impl Future<Output = Told<bool>> + Send;
}

pub(crate) type Bot = fn(&HeaderMap) -> bool;

/// A header as TypeScript reads it: a byte is a character. Of a repeated header `node:http` keeps the first line for some names, `Host`
/// and `Referer` among them, and joins the others.
pub(crate) fn read_header(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    let lines = if name == header::HOST || name == header::REFERER {
        1
    } else {
        usize::MAX
    };
    let mut all = headers
        .get_all(name)
        .iter()
        .take(lines)
        .map(|value| value.as_bytes().iter().copied().map(char::from).collect());
    let first: String = all.next()?;
    Some(all.fold(first, |joined, next: String| joined + ", " + &next))
}

/// Without an `Origin`, or with an empty one, the request passes; otherwise its host must be the `Host` header itself.
pub(crate) fn origin_allowed(headers: &HeaderMap) -> bool {
    let Some(origin) = read_header(headers, header::ORIGIN).filter(|origin| !origin.is_empty())
    else {
        return true;
    };
    read_header(headers, header::HOST).is_some_and(|host| same_origin(Some(&origin), &host))
}

/// `readJsonCapped`. The error is the answer: 204, or 400 for JSON that only JavaScript reads (too deep, or a number beyond a double).
pub(crate) async fn read_body(request: Request) -> Result<Value, StatusCode> {
    read_json_within(request, BODY_CAP)
        .await
        .map_err(|fault| match fault {
            BodyFault::OnlyJavaScript => StatusCode::BAD_REQUEST,
            _ => StatusCode::NO_CONTENT,
        })
}

/// `!body || typeof body !== 'object'`
pub(crate) fn is_object(body: &Value) -> bool {
    body.is_object() || body.is_array()
}

pub(crate) fn now_ms() -> i64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

pub(crate) fn with_cookies(status: StatusCode, cookies: Vec<HeaderValue>) -> Response {
    let mut response = status.into_response();
    for cookie in cookies {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

pub fn routes<W: Who>(who: W) -> Router<Cx> {
    router(who, is_bot_request)
}

fn router<W: Who>(who: W, bot: Bot) -> Router<Cx> {
    let post = move |State(cx): State<Cx>,
                     Extension(ClientIp(ip)): Extension<ClientIp>,
                     request: Request| {
        post_outcome(who.clone(), bot, cx, ip.to_string(), request)
    };
    Router::new().route("/api/track/outcome", exports().post(post).done())
}

async fn post_outcome<W: Who>(who: W, bot: Bot, cx: Cx, ip: String, request: Request) -> Response {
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
    let revoke = body.get("op").and_then(Value::as_str) == Some("revoke");
    // A withdrawal is honoured even when the flag is off again.
    if !revoke && cx.config.get("OUTCOME_SESSIONS") != Some("1") {
        return StatusCode::NO_CONTENT.into_response();
    }
    let db = cx.db.clone();
    let work = record(who, bot, cx, ip, headers, body);
    // A beacon's sender has often left by now; the work is finished all the same.
    let cookies = db.run_to_end(work).await.unwrap_or_else(|error| {
        tracing::error!("[outcome-beacon] {error}");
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
        .rate_limit("track-outcome", &ip, 120, Window::minutes(1))
        .await;
    if !limit.success {
        return Ok(Vec::new());
    }
    let mut cookies = Vec::new();
    let op = body.get("op").and_then(Value::as_str);
    let done = if op == Some("revoke") {
        let told = who.profile_id(&cx, &headers).await;
        cookies.extend(told.cookies);
        let gate = Gate {
            consent: false,
            bot: false,
            staff: false,
        };
        let nothing = |_, _| async { Ok(None) };
        handle_beacon(&cx.db, &body, gate, nothing, now_ms(), told.value).await
    } else {
        let consent = server_consent(&headers, now_ms()).a;
        let bot = bot(&headers);
        let mut staff = false;
        if matches!(op, Some("action" | "landing")) {
            let told = who.admin_by_claims(&cx, &headers).await;
            cookies.extend(told.cookies);
            staff = told.value;
        }
        let gate = Gate {
            consent,
            bot,
            staff,
        };
        let (db, asked, cookies) = (&cx.db, &who, &mut cookies);
        let (cx, headers) = (&cx, &headers);
        let claim = move |kind, listing_id| async move {
            let told = asked.profile_id(cx, headers).await;
            cookies.extend(told.cookies);
            match told.value {
                Some(me) => owns(db, me, kind, listing_id).await,
                None => Ok(None),
            }
        };
        handle_beacon(db, &body, gate, claim, now_ms(), None).await
    };
    if let Err(error) = done {
        tracing::error!("[outcome-beacon] {error}");
    }
    Ok(cookies)
}

/// A claim must be true for the signed-in caller: their own listing, or their own thread about it.
async fn owns(
    db: &Db,
    me: Uuid,
    kind: ActionKind,
    listing_id: String,
) -> Result<Option<Owned>, DbError> {
    Ok(match kind {
        ActionKind::Listing => {
            let row: Option<(String, Option<Uuid>)> = sqlx::query_as(
                r#"SELECT l."sellerId", s."ownerId" FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" WHERE l.id = $1"#,
            )
            .bind(listing_id)
            .fetch_optional(db)
            .await?;
            row.filter(|(_, owner)| *owner == Some(me))
                .map(|(seller_id, _)| Owned {
                    seller_id: Some(seller_id),
                    conversation_id: None,
                })
        }
        ActionKind::Contact => {
            let id: Option<String> = sqlx::query_scalar(
                r#"SELECT id FROM "Conversation" WHERE "listingId" = $1 AND "buyerProfileId" = $2 ORDER BY id LIMIT 1"#,
            )
            .bind(listing_id)
            .bind(me)
            .fetch_optional(db)
            .await?;
            id.map(|id| Owned {
                seller_id: None,
                conversation_id: Some(id),
            })
        }
    })
}

#[cfg(test)]
#[path = "track_tests.rs"]
mod tests;
