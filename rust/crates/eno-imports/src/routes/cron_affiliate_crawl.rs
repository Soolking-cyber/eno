//! `src/app/api/cron/affiliate-crawl/route.ts`; unit `area:cron-affiliate-crawl#1`, note `area-cron-affiliate-crawl-1.md`.
//!
//! The nightly price and stock read of the shops whose own pages are read. What it does is [`affiliate_night`]; here is who may start it.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use eno_guard::{ApiError, Json, as_next_sends, cron_allowed, only_get, without_head};
use js_compat::text;
use serde_json::{Map, Value};

use crate::affiliate_night::{NightAnswer, NightSource, affiliate_night};

const PATH: &str = "/api/cron/affiliate-crawl";

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs.
fn asks_for_dry_run(query: &str) -> bool {
    // `parse_query` drops one leading `?`; in `??dry=0` the second one belongs to the name.
    js_compat::url::parse_query(&format!("?{query}"))
        .iter()
        .any(|(name, value)| {
            let name = name.to_ascii_lowercase();
            let value = text::trim(value).to_ascii_lowercase();
            let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
            name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
        })
}

async fn crawl(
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
    answer(&db, async move {
        affiliate_night(&cx, NightSource::Crawl).await
    })
    .await
}

/// What `route()` does with an error nobody caught: the log gets the cause, the timer `internal_error`.
fn unhandled(error: &DbError) -> ApiError {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = [("op", "route.unhandled"), ("path", PATH), ("method", "GET")];
    let context = context.map(|(name, value)| (name.to_owned(), Value::from(value)));
    log_error(error, Map::from_iter(context));
    ApiError::internal()
}

/// A night takes longer than a caller may wait: it goes on when the caller hangs up, as a Next handler does.
async fn answer(
    db: &Db,
    night: impl Future<Output = NightAnswer> + Send + 'static,
) -> Result<Response, ApiError> {
    let night = db.run_to_end(async move { Ok::<_, DbError>(night.await) });
    let night = night.await.map_err(|error| unhandled(&error))?;
    Ok((night.status, Json(night.body)).into_response())
}

/// HEAD is a 405 and starts nothing: Next would run the whole night for it (DECISIONS 4 and 19).
pub fn routes() -> Router<Cx> {
    as_next_sends(without_head(Router::new().route(PATH, only_get(crawl))))
}

#[cfg(test)]
#[path = "cron_affiliate_crawl_tests.rs"]
mod tests;
