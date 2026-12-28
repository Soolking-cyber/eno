//! `src/app/api/cron/fb-import/route.ts`; unit `area:cron-fb-import#1`, note `area-cron-fb-import-1.md`.
//!
//! Hourly: deletes and unsticks old Facebook imports, then sorts up to 50 items that the report's own run did not reach.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;
use std::sync::Arc;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_core::fb_import_jobs::sweep_import_jobs;
use eno_db::{DbError, DbTime};
use eno_guard::{ApiError, Json, Secret, cron_allowed, only_get, without_head};
use eno_trust::ai_moderation::Pixels;
use js_compat::text;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::fb_import_sort::sort_pending_items;

const PATH: &str = "/api/cron/fb-import";
/// The items of one run: `sortPendingItems(50)`.
const SORT_LIMIT: u32 = 50;

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs.
fn asks_for_dry_run(query: &str) -> bool {
    // `parse_query` takes one `?` off the front; a second one belongs to the first name, as in `new URL(url).searchParams`.
    js_compat::url::parse_query(&format!("?{query}"))
        .iter()
        .any(|(name, value)| {
            let name = name.to_ascii_lowercase();
            let value = text::trim(value).to_ascii_lowercase();
            let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
            name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
        })
}

/// Who may start a run: the secret first, then the question about a dry run.
fn gate(secret: Option<&Secret>, query: &str, headers: &HeaderMap) -> Result<(), ApiError> {
    if !cron_allowed(secret, headers) {
        return Err(ApiError::not_cron());
    }
    if asks_for_dry_run(query) {
        return Err(ApiError::bad_request());
    }
    Ok(())
}

/// The sweep, then the sort. A sweep that fails leaves the sort unstarted.
async fn job<S, T>(
    sweep: impl Future<Output = Result<S, DbError>>,
    sort: impl Future<Output = Result<T, DbError>>,
) -> Result<(S, T), DbError> {
    let swept = sweep.await?;
    Ok((swept, sort.await?))
}

/// `{ ...swept, ...sorted }`, in the order of the TypeScript objects. `stoppedBy` is always there: the word, or null.
fn body(
    timed_out: impl Serialize,
    deleted: impl Serialize,
    unstuck: impl Serialize,
    sorted: impl Serialize,
    stopped_by: impl Serialize,
) -> Value {
    json!({
        "timedOut": timed_out,
        "deleted": deleted,
        "unstuck": unstuck,
        "sorted": sorted,
        "stoppedBy": stopped_by,
    })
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

async fn cron_fb_import(
    cx: Cx,
    pixels: Arc<impl Pixels + Send + 'static>,
    query: Option<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    gate(
        cx.config.secret("CRON_SECRET").as_ref(),
        query.as_deref().unwrap_or_default(),
        &headers,
    )?;
    let db = cx.db.clone();
    // A caller that hangs up (curl after 900 s) must not stop the run half-way.
    let run = db.run_to_end(async move {
        let sweep = sweep_import_jobs(&cx.db, DbTime::now());
        job(sweep, sort_pending_items(&cx, &*pixels, SORT_LIMIT)).await
    });
    let (swept, sort) = run.await.map_err(|error| unhandled(&error))?;
    let body = body(
        swept.timed_out,
        swept.deleted,
        swept.unstuck,
        sort.sorted,
        sort.stopped_by,
    );
    Ok(Json(body).into_response())
}

/// `pixels`: the photo process (package P1). ⚠️ Nothing in the workspace implements it yet, so the server hands it in.
///
/// HEAD is a 405 and starts nothing: Next would run the whole job for it (decisions 4 and 19).
pub fn routes(pixels: impl Pixels + Send + 'static) -> Router<Cx> {
    let pixels = Arc::new(pixels);
    let get = async move |State(cx): State<Cx>, RawQuery(query): RawQuery, headers: HeaderMap| {
        cron_fb_import(cx, pixels, query, headers).await
    };
    without_head(Router::new().route(PATH, only_get(get)))
}

#[cfg(test)]
#[path = "cron_fb_import_tests.rs"]
mod tests;
