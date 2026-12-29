//! `src/app/api/cron/teacher-job-dms/route.ts`; unit `area:cron-teacher-job-dms#1`, note `area-cron-teacher-job-dms-1.md`.
//!
//! Every 30 minutes by day: one run of the teachers' job messages. What it does, and its modes: [`crate::job_dms_run`].
//!
//! ⛔ A run that did not do its job answers 500 with the same body: `eno-cron.sh` fails the unit only on another status than 200. It
//! prints the first 200 bytes and `job-dms/install.sh` looks for `"ok":true` and `"stop":"busy"` in the text, so the keys are short, the
//! body has no spaces and `stop` comes second.
//!
//! Where it differs from TypeScript: HEAD is a 405 (decision 4), and there is no `marketplace_only` (decision 1).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use js_compat::text;
use serde_json::{Map, Value};

use crate::job_dms_run::{RunMode, RunResult, Stopped, run_job_dms};

const PATH: &str = "/api/cron/teacher-job-dms";

/// `readDryRun(url, true)`. `None` is a 400 and nothing runs: whoever typed "dry" never gets a real run.
fn read_dry_run(query: &str) -> Option<bool> {
    let mut dry = false;
    // The `?` is the one `parse_query` drops: a second one is part of the first name, as it is for `new URL`.
    for (name, value) in js_compat::url::parse_query(&format!("?{query}")) {
        let name = name.to_ascii_lowercase();
        if !name.contains("dry") {
            continue;
        }
        if !matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run") {
            return None;
        }
        match text::trim(&value).to_ascii_lowercase().as_str() {
            "0" | "false" | "no" => {}
            "1" | "true" | "yes" => dry = true,
            _ => return None,
        }
    }
    Some(dry)
}

const fn stop_name(stopped: Stopped) -> &'static str {
    match stopped {
        Stopped::Quiet => "quiet",
        Stopped::Ceiling => "ceiling",
        Stopped::NoOperator => "no-operator",
        Stopped::Busy => "busy",
        Stopped::LockError => "lock-error",
        Stopped::Deadline => "deadline",
    }
}

const fn mode_name(mode: RunMode) -> &'static str {
    match mode {
        RunMode::Shadow => "shadow",
        RunMode::Live => "live",
        RunMode::Dry => "dry",
    }
}

/// The run's counts under their short names, in the order of the wire.
fn reply(r: &RunResult) -> (StatusCode, Value) {
    // The two stops that are the job done, by name: one added later is never a quiet success.
    let done = matches!(r.stopped, None | Some(Stopped::Quiet | Stopped::Ceiling));
    let ok = r.failed == 0 && done;
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    let stop = r.stopped.map(|stopped| ("stop", stop_name(stopped).into()));
    let counts = [
        ("m", mode_name(r.mode).into()),
        ("s", r.sent.into()),
        ("f", r.failed.into()),
        ("st", r.stops.into()),
        ("pz", r.paused.unwrap_or(0).into()),
        ("lp", r.lapsed.unwrap_or(0).into()),
        ("rd", r.read.into()),
        ("rdy", r.ready.into()),
        ("h", r.held.into()),
        ("d", r.dropped.into()),
        ("x", r.expired.into()),
        ("t", r.teachers.into()),
        ("sh", r.shadow.into()),
        ("sk", r.skipped.into()),
    ];
    let body = [("ok", ok.into())].into_iter().chain(stop).chain(counts);
    let body = body.map(|(name, value): (&str, Value)| (name.to_owned(), value));
    (status, body.collect())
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

async fn answer<F>(
    cx: Cx,
    query: Option<String>,
    headers: HeaderMap,
    run: impl FnOnce(Cx, bool) -> F,
) -> Result<Response, ApiError>
where
    F: Future<Output = Result<RunResult, Error>> + Send + 'static,
{
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    let dry =
        read_dry_run(query.as_deref().unwrap_or_default()).ok_or_else(ApiError::bad_request)?;
    let run = run(cx.clone(), dry);
    // A caller that hangs up (curl after 900 s) stops neither the run, which would keep its lock, nor the line about its error.
    let work = async move { Ok(run.await.map_err(|error| unhandled(&error))) };
    let result = cx.db.run_to_end(work).await;
    let result = result.map_err(|error: Error| unhandled(&error))??;
    let (status, body) = reply(&result);
    Ok((status, Json(body)).into_response())
}

/// HEAD is a 405 and starts nothing: Next would send the messages for it (decision 4).
fn router<F>(run: impl Fn(Cx, bool) -> F + Clone + Send + Sync + 'static) -> Router<Cx>
where
    F: Future<Output = Result<RunResult, Error>> + Send + 'static,
{
    let get = async move |State(cx): State<Cx>, RawQuery(query): RawQuery, headers: HeaderMap| {
        answer(cx, query, headers, run).await
    };
    without_head(Router::new().route(PATH, only_get(get)))
}

/// `now` is for the tests: the day and the quiet hours differ.
fn routes_at(now: Option<DbTime>) -> Router<Cx> {
    router(move |cx, dry| run_job_dms(cx, dry, now))
}

pub fn routes() -> Router<Cx> {
    routes_at(None)
}

#[cfg(test)]
#[path = "cron_teacher_job_dms_tests.rs"]
mod tests;
