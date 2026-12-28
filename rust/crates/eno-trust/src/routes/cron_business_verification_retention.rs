//! `src/app/api/cron/business-verification-retention/route.ts`; unit `area:cron-business-verification-retention#1`, note
//! `area-cron-business-verification-retention-1.md`.
//!
//! The daily job that deletes the papers of decided business cases, 30 days after the decision. What it does is
//! [`sweep_verification_retention`]; here is who may start it, and what the timer reads.
//!
//! ⛔ A run that leaves any paper past its day is a 500 with the counts: `eno-cron.sh` fails on anything but 200, so the unit shows it.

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
use serde_json::{Map, Value, json};

use crate::business_verification_service::{RetentionSweep, sweep_verification_retention};

const PATH: &str = "/api/cron/business-verification-retention";
/// The rows of one batch, the default of `sweepVerificationRetention`.
const BATCH: i64 = 200;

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

fn answer(sweep: &RetentionSweep, checked_at: DbTime) -> (StatusCode, Value) {
    let left = [
        sweep.failed,
        sweep.malformed,
        sweep.skipped_non_terminal,
        sweep.remaining,
    ];
    let ok = left == [0; 4];
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    let body = json!({
        "ok": ok,
        "swept": sweep.swept,
        "failed": sweep.failed,
        "malformed": sweep.malformed,
        "skippedNonTerminal": sweep.skipped_non_terminal,
        "remaining": sweep.remaining,
        "checkedAt": checked_at,
    });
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
    let db = cx.db.clone();
    // A caller that hangs up (curl after 900 s) must not stop the run between the deleted files and the row that names them.
    let run =
        db.run_to_end(async move { sweep_verification_retention(&cx, DbTime::now(), BATCH).await });
    let sweep = run.await.map_err(|error| unhandled(&error))?;
    let (status, body) = answer(&sweep, DbTime::now());
    Ok((status, Json(body)).into_response())
}

/// HEAD is a 405 and deletes nothing: Next would run the whole job for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(retention)))
}

#[cfg(test)]
#[path = "cron_business_verification_retention_tests.rs"]
mod tests;
