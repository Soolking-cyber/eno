//! `src/app/api/partner-inbox/leads/route.ts`; unit `area:partner-inbox#1`, note `area-partner-inbox-1.md`.
//!
//! For Reach's server, with a token of its own: this one opens names and addresses, the counter's only a number. `GET` is the enquiries
//! after a moment, off (404) unless `PARTNER_LEADS_EXPORT` is `1` and `PARTNER_LEADS_FROM` is a time. ⛔ `POST`, which of these people are
//! gone or blocked a shop, needs neither: with the export switched off Reach must still learn whose data to delete.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{RawQuery, Request, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use eno_core::cx::{Config, Cx};
use eno_db::DbTime;
use eno_guard::{BodyFault, code, exports, read_json_within};
use eno_messages::partner_chat_leads::{
    BlockedPair, MAX_PAGE, NOTICE_FROM, ReachToken, blocked_pairs, gone_buyers, partner_leads_after,
};
use js_compat::{date, number, text::utf16_truncate, url::Query};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use super::partner_inbox_counts::{answered, refusal, refused};

/// 5,000 ids are 195 KB. TypeScript has no bound of its own.
const MAX_BODY: usize = 1024 * 1024;
const MAX_IDS: usize = 5000;
const MAX_AFTER_ID: usize = 120;

#[derive(Serialize)]
struct Lost {
    gone: Vec<Uuid>,
    blocked: Vec<BlockedPair>,
}

pub fn routes() -> Router<Cx> {
    let route = exports().get(get).post(post).done();
    Router::new().route("/api/partner-inbox/leads", route)
}

fn token(config: &Config) -> Option<ReachToken> {
    ReachToken::from_config(config, "PARTNER_LEADS_TOKEN")
}

/// `new Date(text)` in milliseconds. A text at whose meaning JavaScript would guess (`12` is December 2001) is no time here.
fn time(text: &str) -> Option<f64> {
    date::parse(text).ok().filter(|ms| ms.is_finite())
}

async fn get(State(cx): State<Cx>, RawQuery(query): RawQuery, headers: HeaderMap) -> Response {
    let exporting = cx.config.get("PARTNER_LEADS_EXPORT") == Some("1");
    let token = token(&cx.config).filter(|_| exporting);
    if let Some(refusal) = refused(token.as_ref(), &headers) {
        return refusal;
    }
    let Some(from) = cx.config.get("PARTNER_LEADS_FROM").and_then(time) else {
        return refusal(code!("not_found"), StatusCode::NOT_FOUND);
    };
    let query = Query::parse(query.as_deref().unwrap_or_default());
    let named = |name| query.get(name).filter(|value| !value.is_empty());
    let Some(asked) = named("after").map_or(Some(0.0), time) else {
        return refusal(code!("bad_after"), StatusCode::BAD_REQUEST);
    };
    // Before the floor: from the floor itself and without a key, which takes an enquiry at the floor and never one before it.
    let floor = from.max(NOTICE_FROM as f64);
    let (after, after_id) = if asked < floor {
        (floor, String::new())
    } else {
        let key = named("afterId").unwrap_or_default();
        (asked, utf16_truncate(key, MAX_AFTER_ID))
    };
    let limit = named("limit").map_or(MAX_PAGE, number::from_text);
    // Whole milliseconds, which an i64 holds. The years after 9999, which Postgres does not read as JavaScript writes them.
    let page = match DbTime::from_millis(after as i64) {
        Some(after) => partner_leads_after(&cx, after, &after_id, limit)
            .await
            .map_err(|error| error.to_string()),
        None => Err("a time after the year 9999".to_owned()),
    };
    answered(page, "partner-inbox.leads")
}

async fn post(State(cx): State<Cx>, request: Request) -> Response {
    if let Some(refusal) = refused(token(&cx.config).as_ref(), request.headers()) {
        return refusal;
    }
    // More is refused, never cut short: Reach would take an id nobody looked at for a living account.
    let too_many = || refusal(code!("too_many_ids"), StatusCode::PAYLOAD_TOO_LARGE);
    let mut body = match read_json_within(request, MAX_BODY).await {
        Ok(body) => body,
        Err(BodyFault::TooLarge) => return too_many(),
        Err(_) => Value::Null,
    };
    let Some(Value::Array(ids)) = body.get_mut("buyerIds").map(Value::take) else {
        return refusal(code!("bad_body"), StatusCode::BAD_REQUEST);
    };
    let ids = ids.into_iter().filter_map(|id| match id {
        Value::String(id) => Some(id),
        _ => None,
    });
    let ids: Vec<String> = ids.collect();
    if ids.len() > MAX_IDS {
        return too_many();
    }
    let lost = tokio::try_join!(gone_buyers(&cx.db, &ids), blocked_pairs(&cx.db, &ids));
    let lost = lost.map(|(gone, blocked)| Lost { gone, blocked });
    answered(lost, "partner-inbox.lost")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "partner_inbox_leads_tests.rs"]
mod tests;
