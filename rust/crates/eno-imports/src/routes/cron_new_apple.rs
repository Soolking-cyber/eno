//! `src/app/api/cron/new-apple/route.ts`; unit `area:cron-new-apple#1`, note `area-cron-new-apple-1.md`.
//!
//! Who may start the night of the new Apple rows, and what its caller gets. What the night does is [`new_apple_night`].
//!
//! Where it differs from TypeScript: HEAD is a 405 and starts nothing (decision 4), and a refresh of the pages that Next
//! refuses is a 500, after all three shops are done (decision 47).
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_guard::{ApiError, Json, as_next_sends, cron_allowed, only_get, without_head};
use js_compat::text;
use serde_json::{Map, Value};

use crate::new_apple_night::new_apple_night;

const PATH: &str = "/api/cron/new-apple";

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs.
fn asks_for_dry_run(query: &str) -> bool {
    // The `?` is the one `parse_query` drops: a second one is part of the first name, as it is for `new URL`.
    js_compat::url::parse_query(&format!("?{query}"))
        .iter()
        .any(|(name, value)| {
            let name = name.to_ascii_lowercase();
            let value = text::trim(value).to_ascii_lowercase();
            let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
            name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
        })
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

/// 502 when the night says that something is wrong: the timer's unit then fails.
async fn night(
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
    // A night takes longer than a caller may wait: it goes on when the caller hangs up, as a Next handler does, and so does
    // the line about its error.
    let db = cx.db.clone();
    let run = db.run_to_end(async move {
        let night = new_apple_night(&cx, DbTime::now()).await;
        Ok(night.map_err(|error| unhandled(&error)))
    });
    let body = run.await.map_err(|error: Error| unhandled(&error))??;
    let status = if body["ok"] == true {
        StatusCode::OK
    } else {
        StatusCode::BAD_GATEWAY
    };
    Ok((status, Json(body)).into_response())
}

/// HEAD is a 405 and starts nothing: Next would run the whole night for it (decision 4).
pub fn routes() -> Router<Cx> {
    as_next_sends(without_head(Router::new().route(PATH, only_get(night))))
}

#[cfg(test)]
#[path = "cron_new_apple_tests.rs"]
mod tests;
