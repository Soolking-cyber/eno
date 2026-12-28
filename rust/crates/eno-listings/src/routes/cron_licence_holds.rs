//! `src/app/api/cron/licence-holds/route.ts`; unit `area:cron-licence-holds#1`, note `area-cron-licence-holds-1.md`.
//!
//! The daily run, at 00:00 in Vietnam, that takes down listings in e-Visa or Legal & permits which nobody approved. What it does is
//! [`sweep_licence_holds`]; here is who may start it, and what the timer reads.
//!
//! ⛔ `eno-cron.sh` fails on anything but 200, so every refusal is a 500. Its journal keeps the first 200 bytes of an answer: the reason and
//! the counts come before the ids.
//!
//! Not ported: the answer `grandfather_unresolved`. The sweep cannot give that refusal (see the head of its file), in TypeScript neither.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt::Display;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_bridge::Purge;
use eno_core::cx::Cx;
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_trust::licence_check::{
    LICENCE_SWEEP_MAX_PULL, LicenceError, LicenceSweepResult, SweepOptions, SweepRefusal,
    sweep_licence_holds,
};
use js_compat::{number, text, url::Query};
use serde_json::{Map, Value, json};

use crate::categories::scope_of;

const PATH: &str = "/api/cron/licence-holds";
/// What `?max=` may raise the limit to. A run that would take down more is a bug to look at.
const MAX_PULL_CEILING: f64 = 500.0;

/// `readDryRun(url, true)` of `route()`. Whatever looks like a dry run and is not clearly one or clearly none is refused: nobody who typed
/// "dry" gets a real run.
fn read_dry_run(query: &Query) -> Result<bool, ApiError> {
    let mut dry = false;
    for (name, value) in query.iter() {
        let name = name.to_ascii_lowercase();
        if !name.contains("dry") {
            continue;
        }
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        match text::trim(value).to_ascii_lowercase().as_str() {
            "0" | "false" | "no" if known => {}
            "1" | "true" | "yes" if known => dry = true,
            _ => return Err(ApiError::bad_request()),
        }
    }
    Ok(dry)
}

/// The first `?max=`, a whole number from 1 to 500 as JavaScript's `Number` reads it. `None` for any other value.
fn read_max(query: &Query) -> Option<usize> {
    let Some(max) = query.get("max") else {
        return Some(LICENCE_SWEEP_MAX_PULL);
    };
    let n = number::from_text(max);
    (n.fract() == 0.0 && (1.0..=MAX_PULL_CEILING).contains(&n)).then_some(n as usize)
}

fn refusal(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({ "ok": false, "error": code }))).into_response()
}

/// `None`: a `?max=` that is no such number.
fn read_options(query: &str) -> Result<Option<SweepOptions>, ApiError> {
    // The `?` is the one the parser drops: a second one belongs to the first name, as in `new URL(url).searchParams`.
    let query = Query::parse(&format!("?{query}"));
    let dry_run = read_dry_run(&query)?;
    Ok(read_max(&query).map(|max_pull| SweepOptions { dry_run, max_pull }))
}

/// What `route()` does with an error nobody caught: the log gets the cause, the timer `internal_error`.
fn unhandled(error: &impl Display) -> ApiError {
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

/// The home page's rows are in its kept copy.
fn home_changed(result: &LicenceSweepResult) -> bool {
    result.refused.is_none() && !result.dry_run && result.pulled > 0
}

fn report(result: &LicenceSweepResult, max_pull: usize) -> Result<Response, ApiError> {
    let (status, head) = match result.refused {
        None => (StatusCode::OK, json!({ "ok": true })),
        // The reason, how many and the limit first; a field that comes again below keeps its place here.
        Some(refused @ SweepRefusal::MassPull) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "ok": false, "refused": refused, "wouldPull": result.would_pull, "maxPull": max_pull }),
        ),
    };
    match (head, serde_json::to_value(result)) {
        (Value::Object(mut body), Ok(Value::Object(counts))) => {
            body.extend(counts);
            Ok((status, Json(body)).into_response())
        }
        (_, Err(error)) => Err(unhandled(&error)),
        _ => Err(unhandled(&"a sweep's result is no object")),
    }
}

fn answer(
    swept: Result<LicenceSweepResult, LicenceError>,
    max_pull: usize,
) -> Result<Response, ApiError> {
    match swept {
        Ok(result) => report(&result, max_pull),
        Err(LicenceError::DeskUnresolved) => Ok(refusal(
            StatusCode::INTERNAL_SERVER_ERROR,
            "desk_unresolved",
        )),
        Err(error) => Err(unhandled(&error)),
    }
}

async fn licence_holds(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    let Some(options) = read_options(query.as_deref().unwrap_or_default())? else {
        return Ok(refusal(StatusCode::BAD_REQUEST, "bad_request"));
    };
    let scope = scope_of(&cx).map_err(|error| unhandled(&error))?;
    let db = cx.db.clone();
    // A caller that hangs up must not stop the run between two rows, nor between the last one and the pages.
    let run = db.run_to_end(async move {
        let result = sweep_licence_holds(&cx, &scope, options).await?;
        if home_changed(&result) {
            let mut pages = Purge::default();
            pages.path("/");
            cx.bridge.refresh(&cx.db, pages).await;
        }
        Ok(result)
    });
    answer(run.await, options.max_pull)
}

/// HEAD is a 405 and takes nothing down: Next would run the whole sweep for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(licence_holds)))
}

#[cfg(test)]
#[path = "cron_licence_holds_tests.rs"]
mod tests;
