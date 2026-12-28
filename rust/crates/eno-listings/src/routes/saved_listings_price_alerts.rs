//! `src/app/api/saved-listings/price-alerts/route.ts`; unit `area:saved-listings#1`, note `area-saved-listings-1.md`.
//!
//! The account's price-drop alerts switch. An OFF is never rate-limited and never refused for its notice. No agent may use it: it cannot
//! consent for the person.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use eno_base::acting_account::acting_account_mismatch;
use eno_core::cx::{Cx, Error};
use eno_db::Db;
use eno_guard::{
    ApiError, JSON_BODY_CAP, Limit, RateLimiter, code, error_text, exports, read_json_within,
};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use super::saved_listings::{Asked, Failure, Own, caller, finished, private, signed_in};
use crate::price_alerts::{read_price_alerts, set_price_alerts};
use crate::price_drop::PRICE_ALERT_NOTICE_VERSION;

const PATH: &str = "/api/saved-listings/price-alerts";
const SWITCH_ONS: Limit = Limit {
    bucket: "saved-price-alerts",
    max: 20,
    window_sec: 3600,
    strict: true,
};
/// In characters: `z.string().max(40)` does not count an emoji twice.
const MAX_NOTICE: usize = 40;

pub fn routes() -> Router<Cx> {
    let own = Arc::new(Own::default());
    let for_post = own.clone();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let caller = caller(&cx, &own, &request);
        let asked = Asked::of(&request);
        let answer = async { read(&cx.db, signed_in(caller.as_ref()).await?).await }.await;
        finished(caller.as_ref(), &asked, answer)
    };
    let post = async move |State(cx): State<Cx>, request: Request| {
        let caller = caller(&cx, &for_post, &request);
        let asked = Asked::of(&request);
        let answer = async {
            let profile = signed_in(caller.as_ref()).await?;
            let headers = request.headers().clone();
            let (db, id) = (cx.db.clone(), profile.to_string());
            // A withdrawal goes through even when the page that sent it is closed.
            let store = async move |on: bool, shown: Option<String>| {
                let own = db.clone();
                db.run_to_end(async move {
                    set_price_alerts(&own, &id, on, shown.as_deref())
                        .await
                        .map_err(|error| Stored(format!("{error:?}")))
                })
                .await
                .map_err(|error| Failure::Broke(Error::Other(error.0)))
            };
            switch(&cx.db, profile, &headers, request, store).await
        }
        .await;
        finished(caller.as_ref(), &asked, answer)
    };
    Router::new().route(PATH, exports().get(get).post(post).done())
}

/// What the log gets when the switch could not be saved.
struct Stored(String);

impl From<eno_db::DbError> for Stored {
    fn from(error: eno_db::DbError) -> Self {
        Self(error.to_string())
    }
}

#[derive(Serialize)]
struct Switch {
    on: bool,
}

async fn read(db: &Db, profile: Uuid) -> Result<Response, Failure> {
    let on = read_price_alerts(db, &profile.to_string())
        .await
        .map_err(Error::Db)?;
    Ok(private(Switch { on }))
}

/// `Some(None)` is an OFF, `Some(Some(notice))` an ON. An OFF's other keys are not looked at.
fn parse(body: &Value) -> Option<Option<String>> {
    let object = body.as_object()?;
    if !object.get("on")?.as_bool()? {
        return Some(None);
    }
    let notice = object.get("notice")?.as_str()?;
    (notice.chars().count() <= MAX_NOTICE).then(|| Some(notice.to_owned()))
}

/// The POST after the caller is known. `store` is `setPriceAlerts` for that caller.
async fn switch(
    db: &Db,
    profile: Uuid,
    headers: &HeaderMap,
    request: Request,
    store: impl AsyncFnOnce(bool, Option<String>) -> Result<bool, Failure>,
) -> Result<Response, Failure> {
    let body = read_json_within(request, JSON_BODY_CAP)
        .await
        .map_err(|fault| fault.or(code!("bad_request")))?;
    let notice = parse(&body).ok_or(ApiError::bad_request())?;
    // First: a tab that still shows another account must not record this one's consent.
    if acting_account_mismatch(headers, Some(profile)) {
        return Err(ApiError::new(code!("account_changed"), StatusCode::CONFLICT).into());
    }
    if let Some(shown) = &notice {
        // Not `enforce`: this 429 says no time to come back.
        if !db.check(&SWITCH_ONS, &profile.to_string()).await.allowed {
            let limited = code!("rate_limited");
            return Err(ApiError::new(limited, StatusCode::TOO_MANY_REQUESTS).into());
        }
        // `setPriceAlerts` refuses this before it asks anything; said here, after the limit has counted it.
        if shown != PRICE_ALERT_NOTICE_VERSION {
            return Ok(error_text(StatusCode::CONFLICT, "notice_changed"));
        }
    }
    let on = store(notice.is_some(), notice).await?;
    Ok(private(Switch { on }))
}

#[cfg(test)]
#[path = "saved_listings_price_alerts_tests.rs"]
mod tests;
