//! `src/app/api/cron/affiliate-prices/route.ts`; unit `area:cron-affiliate-prices#1`, note `area-cron-affiliate-prices-1.md`.
//!
//! The nightly price read of the shops that have a datafeed. What it does is [`affiliate_night`]; here is who may start it.

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use eno_core::cx::Cx;
use eno_db::DbError;
use eno_guard::{ApiError, Json, as_next_sends, cron_allowed, only_get, without_head};
use js_compat::text;

use crate::affiliate_night::{NightSource, affiliate_night};

const PATH: &str = "/api/cron/affiliate-prices";

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs.
fn asks_for_dry_run(query: &str) -> bool {
    // The address's own `?` is already gone, so a second one is part of the first name; `parse_query` would drop it.
    js_compat::url::parse_query(&format!("?{query}"))
        .iter()
        .any(|(name, value)| {
            let name = name.to_ascii_lowercase();
            let value = text::trim(value).to_ascii_lowercase();
            let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
            name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
        })
}

async fn prices(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    if asks_for_dry_run(query.as_deref().unwrap_or_default()) {
        return Err(ApiError::bad_request());
    }
    let db = cx.db.clone();
    // The night goes on when the caller hangs up, as a Next handler does.
    let night = db
        .run_to_end(async move { Ok::<_, DbError>(affiliate_night(&cx, NightSource::Feed).await) });
    let night = night.await.map_err(|error| {
        tracing::error!(path = PATH, method = "GET", %error, "route.unhandled");
        ApiError::internal()
    })?;
    Ok((night.status, Json(night.body)).into_response())
}

/// HEAD is a 405 and starts nothing: Next would run the whole night for it (DECISIONS 4 and 19).
pub fn routes() -> Router<Cx> {
    as_next_sends(without_head(Router::new().route(PATH, only_get(prices))))
}

#[cfg(test)]
#[path = "cron_affiliate_prices_tests.rs"]
mod tests;
