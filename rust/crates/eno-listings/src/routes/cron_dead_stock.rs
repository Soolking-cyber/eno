//! `src/app/api/cron/dead-stock/route.ts`; unit `area:cron-dead-stock#1`, note `area-cron-dead-stock-1.md`.
//! Where it differs from TypeScript: HEAD is a 405 and starts nothing (decision 4); a real run without the storage
//! address is refused.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use js_compat::{text, url::Query};
use serde::Serialize;
use serde_json::Map;

use crate::dead_stock::{DeadStockOptions, DeadStockResult, purge_dead_stock};
use crate::dead_stock_media::{MediaResult, sweep_dead_stock_media};

const PATH: &str = "/api/cron/dead-stock";
/// Photo batches stop starting at this point of the run, but get a minute at least.
const RUN_MS: u64 = 240_000;
const MEDIA_MIN_MS: u64 = 60_000;

pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(get)))
}

/// `readDryRun` of `src/lib/api/dry-run.ts`, for a job that has a dry run. `None`: a 400, and nothing runs.
fn read_dry_run(query: &str) -> Option<bool> {
    let mut dry = false;
    // The `&` keeps a second `?` as part of the first name, as `new URL` does; the parser would drop it.
    for (name, raw) in Query::parse(&format!("&{query}")).iter() {
        let name = name.to_ascii_lowercase();
        if !name.contains("dry") {
            continue;
        }
        let value = text::trim(raw).to_ascii_lowercase();
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        if known && matches!(value.as_str(), "0" | "false" | "no") {
            continue;
        }
        if !known || !matches!(value.as_str(), "1" | "true" | "yes") {
            return None;
        }
        dry = true;
    }
    Some(dry)
}

#[derive(Serialize)]
struct Reply {
    ok: bool,
    #[serde(flatten)]
    result: DeadStockResult,
    media: Option<MediaResult>,
    #[serde(rename = "checkedAt")]
    checked_at: DbTime,
}

/// Says which files are ours.
const STORAGE_HOST: &str = "NEXT_PUBLIC_SUPABASE_URL";

async fn run(cx: Cx, dry_run: bool) -> Result<Reply, Error> {
    // Which photos are ours cannot be told without it: the listings would be gone and their photos queued nowhere. TypeScript runs on.
    let host = cx
        .config
        .get(STORAGE_HOST)
        .map(|host| host.trim_end_matches('/'));
    if !dry_run && host.is_none_or(str::is_empty) {
        return Err(Error::Other(format!("{STORAGE_HOST} is not set")));
    }
    let started = Instant::now();
    // A failing purge still sweeps the photos already queued, then fails the run.
    let result = purge_dead_stock(&cx, DbTime::now(), DeadStockOptions { dry_run }).await;
    let media = if dry_run {
        None
    } else {
        let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let budget = RUN_MS.saturating_sub(elapsed).max(MEDIA_MIN_MS);
        Some(sweep_dead_stock_media(&cx, DbTime::now(), Duration::from_millis(budget)).await?)
    };
    Ok(Reply {
        ok: true,
        result: result?,
        media,
        checked_at: DbTime::now(),
    })
}

async fn get(State(cx): State<Cx>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return ApiError::not_cron().into_response();
    }
    let Some(dry_run) = read_dry_run(query.as_deref().unwrap_or_default()) else {
        return ApiError::bad_request().into_response();
    };
    // In a task of its own: a caller that hangs up does not stop the run half way.
    let db = cx.db.clone();
    match db.run_to_end(run(cx, dry_run)).await {
        Ok(reply) => Json(reply).into_response(),
        Err(error) => {
            let mut context = Map::new();
            context.insert("op".to_owned(), "route.unhandled".into());
            context.insert("path".to_owned(), PATH.into());
            context.insert("method".to_owned(), "GET".into());
            let error = ErrorInfo {
                name: Some("Error".to_owned()),
                message: error.to_string(),
                stack: None,
            };
            log_error(error, context);
            ApiError::internal().into_response()
        }
    }
}

#[cfg(test)]
#[path = "cron_dead_stock_tests.rs"]
mod tests;
