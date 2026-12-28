//! `src/app/api/cron/storage-tombstones/route.svc.ts`; unit `area:cron-storage-tombstones#1`, note `area-cron-storage-tombstones-1.md`.
//!
//! Drains the queue of files that must be erased, once a day. `failed > 0` is still a 200: those rows stay queued and are tried again; the
//! numbers reach the timer's journal.
//!
//! ⛔ `?status=1` only reads the queue. Every other value, and none, deletes.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_db::{DbError, DbTime};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use js_compat::text;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::storage_tombstones_sweep_svc::{
    TombstoneStatus, TombstoneSweep, sweep_tombstones, tombstone_status,
};

const PATH: &str = "/api/cron/storage-tombstones";

#[derive(Serialize)]
struct StatusAnswer {
    ok: bool,
    #[serde(flatten)]
    status: TombstoneStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SweepAnswer {
    ok: bool,
    #[serde(flatten)]
    sweep: TombstoneSweep,
    /// When the run ended.
    checked_at: DbTime,
}

/// `new URL(req.url).searchParams`. A second `?` belongs to the first name, and `parse_query` takes one away.
fn search_params(query: Option<&str>) -> Vec<(String, String)> {
    js_compat::url::parse_query(&format!("?{}", query.unwrap_or_default()))
}

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs.
fn asks_for_dry_run(query: &[(String, String)]) -> bool {
    query.iter().any(|(name, value)| {
        let name = name.to_ascii_lowercase();
        let value = text::trim(value).to_ascii_lowercase();
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
    })
}

/// The first `status` counts, as with `searchParams.get`.
fn only_reads(query: &[(String, String)]) -> bool {
    let status = query.iter().find(|(name, _)| name == "status");
    status.is_some_and(|(_, value)| value == "1")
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

async fn storage_tombstones(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    let query = search_params(query.as_deref());
    if asks_for_dry_run(&query) {
        return Err(ApiError::bad_request());
    }
    let now = DbTime::now();
    if only_reads(&query) {
        let status = tombstone_status(&cx, now).await;
        let status = status.map_err(|error| unhandled(&error))?;
        return Ok(Json(StatusAnswer { ok: true, status }).into_response());
    }
    let db = cx.db.clone();
    // A caller that hangs up (curl after 900 s) must not stop the run between a deleted file and its row.
    let run = db.run_to_end(async move { sweep_tombstones(&cx, now).await });
    let sweep = run.await.map_err(|error| unhandled(&error))?;
    let answer = SweepAnswer {
        ok: true,
        sweep,
        checked_at: DbTime::now(),
    };
    Ok(Json(answer).into_response())
}

/// HEAD is a 405 and deletes nothing: Next would run the whole sweep for it (decisions 4 and 19).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(storage_tombstones)))
}

#[cfg(test)]
#[path = "cron_storage_tombstones_tests.rs"]
mod tests;
