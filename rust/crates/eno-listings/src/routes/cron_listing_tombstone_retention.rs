//! `src/app/api/cron/listing-tombstone-retention/route.ts`; unit `area:cron-listing-tombstone-retention#1`, note
//! `area-cron-listing-tombstone-retention-1.md`.
//!
//! The daily job that ends the retention of listing tombstones. What it does is [`sweep_listing_tombstone_retention`]; here is who may
//! start it, and what the timer reads.
//!
//! ⛔ A run that leaves a due listing unreached is a 500 with the counts: `eno-cron.sh` fails on anything but 200, so the unit shows it.
//! A listing under a hold is not a failure.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use js_compat::text;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::listing_tombstone_retention::{
    ListingRetentionResult, sweep_listing_tombstone_retention,
};

const PATH: &str = "/api/cron/listing-tombstone-retention";
/// Which files are ours. Without it the rows would be blanked and no file queued, so nothing runs.
const STORAGE_HOST: &str = "NEXT_PUBLIC_SUPABASE_URL";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    ok: bool,
    #[serde(flatten)]
    result: ListingRetentionResult,
    checked_at: DbTime,
}

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs.
fn asks_for_dry_run(query: &str) -> bool {
    // The `?` is the one the parser drops: a second one belongs to the first name, as in `new URL(url).searchParams`.
    js_compat::url::parse_query(&format!("?{query}"))
        .iter()
        .any(|(name, value)| {
            let name = name.to_ascii_lowercase();
            let value = text::trim(value).to_ascii_lowercase();
            let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
            name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
        })
}

fn answer(result: ListingRetentionResult, checked_at: DbTime) -> (StatusCode, Answer) {
    let ok = result.remaining == 0;
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    let body = Answer {
        ok,
        result,
        checked_at,
    };
    (status, body)
}

/// What `route()` does with an error nobody caught: the log gets the cause, the timer `internal_error`.
fn unhandled(error: &Error) -> ApiError {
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

async fn retention(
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
    let Some(host) = cx.config.get(STORAGE_HOST).map(str::to_owned) else {
        return Err(unhandled(&Error::Other(format!(
            "{STORAGE_HOST} is not set"
        ))));
    };
    let db = cx.db.clone();
    // A caller that hangs up must not stop the run between two batches: in Next the handler runs on.
    let run =
        db.run_to_end(
            async move { sweep_listing_tombstone_retention(&cx, &host, DbTime::now()).await },
        );
    let result = run.await.map_err(|error| unhandled(&error))?;
    let (status, body) = answer(result, DbTime::now());
    Ok((status, Json(body)).into_response())
}

/// HEAD is a 405 and blanks nothing: Next would run the whole job for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(retention)))
}

#[cfg(test)]
#[path = "cron_listing_tombstone_retention_tests.rs"]
mod tests;
