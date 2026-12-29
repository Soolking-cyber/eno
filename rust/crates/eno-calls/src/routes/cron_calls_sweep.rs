//! `src/app/api/cron/calls-sweep/route.ts`; unit `area:cron-calls-sweep#1`, note `area-cron-calls-sweep-1.md`.
//!
//! Every minute: ends the calls that nobody holds any more, and all of them while calls are switched off, drops old numbers and stamps the
//! run. How a call ends is in [`sweep_stale`]; here is who may start it, and what follows.
//!
//! Nothing depends on it to be correct: the call routes end a stale call themselves. But calls can only be switched on while its stamp is
//! fresh.
//!
//! Where it differs from TypeScript: HEAD is a 405 and starts nothing (decision 4). At most four ended calls are followed up at once
//! (decision 5), each within [`AFTER`]. A `call_session` that lacks a column is a 500; there the pattern takes it for a missing table.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use js_compat::text;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::server_config::CallsMode;
use crate::server_session::{Ended, SweepOptions, purge_old_telemetry, stamp_sweep, sweep_stale};

/// What this route asks of `shared:lib/calls/server#1`. The tests answer in its place.
#[cfg(not(test))]
use crate::{
    server_config::{read_calls_config, reset_calls_config_cache},
    server_finish::after_call_ended,
};
#[cfg(test)]
use tests::stand_ins::{after_call_ended, read_calls_config, reset_calls_config_cache};

const PATH: &str = "/api/cron/calls-sweep";
/// What one run ends; the rest waits for the next.
const CALLS: i64 = 500;
/// So many ended calls are followed up at once.
const PLACES: usize = 4;
/// For one of them: it calls the relay and then the push services.
const AFTER: Duration = Duration::from_secs(30);

#[derive(Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
enum Answer {
    /// The tables of the calls are not in this database yet, so there is nothing to sweep, and the run is not stamped.
    NoTables {
        ended: usize,
        kill_all: bool,
        tables: bool,
    },
    Done {
        ended: usize,
        kill_all: bool,
        telemetry_purged: u64,
    },
}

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

fn is_missing_table(error: &Error) -> bool {
    matches!(error, Error::Db(error) if error.sqlstate().as_deref() == Some("42P01"))
}

async fn sweep(cx: &Cx) -> Result<Answer, Error> {
    // ⛔ Never the cached switch: calls may just have been switched on, and a remembered "off" would end those that began since.
    reset_calls_config_cache();
    let config = read_calls_config(&cx.db).await;
    // ⛔ Only a switch that was read as off ends every call, never a failed read.
    let kill_all = config.read_ok && config.mode == CallsMode::Off;
    let options = SweepOptions {
        kill_all,
        limit: Some(CALLS),
        ..SweepOptions::default()
    };
    let calls = match sweep_stale(cx, options).await {
        Ok(calls) => calls,
        Err(error) if is_missing_table(&error) => {
            return Ok(Answer::NoTables {
                ended: 0,
                kill_all,
                tables: false,
            });
        }
        Err(error) => return Err(error),
    };
    let ended = calls.len();
    // ⛔ Before anything else that can fail: no later run gets these calls again, and their relay logins are still good.
    follow_up(cx, calls);
    let telemetry_purged = purge_old_telemetry(cx).await?;
    stamp_sweep(cx).await?;
    Ok(Answer::Done {
        ended,
        kill_all,
        telemetry_purged,
    })
}

/// `after(() => afterCallEnded(…))` for each: takes back the relay logins, writes the call into the chat and stops the ringing.
fn follow_up(cx: &Cx, calls: Vec<Ended>) {
    let places = calls.len().min(PLACES);
    // The one that takes all of them itself is still in time; each has its own limit.
    let limit = AFTER * u32::try_from(calls.len() + 1).unwrap_or(u32::MAX);
    let waiting = Arc::new(Mutex::new(calls.into_iter()));
    for _ in 0..places {
        let (own, waiting) = (cx.clone(), waiting.clone());
        cx.db.spawn_tracked("calls.sweep_after", limit, async move {
            let next = || {
                let mut waiting = waiting.lock().unwrap_or_else(PoisonError::into_inner);
                waiting.next()
            };
            while let Some(Ended { call, reason }) = next() {
                let id = call.row.id;
                let work = after_call_ended(&own, call, reason);
                if tokio::time::timeout(AFTER, work).await.is_err() {
                    tracing::warn!(call_id = %id, "calls.sweep_after took too long");
                }
            }
        });
    }
}

async fn calls_sweep(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Json<Answer>, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    if asks_for_dry_run(query.as_deref().unwrap_or_default()) {
        return Err(ApiError::bad_request());
    }
    let db = cx.db.clone();
    // A caller that hangs up must not stop the run between the end of a call and what is owed after it.
    let run = db.run_to_end(async move { sweep(&cx).await });
    let answer = run.await.map_err(|error| unhandled(&error))?;
    Ok(Json(answer))
}

/// HEAD is a 405 and starts nothing: Next would run the whole sweep for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(calls_sweep)))
}

#[cfg(test)]
#[path = "cron_calls_sweep_tests.rs"]
mod tests;
