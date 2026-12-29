//! `src/app/api/cron/classroom-sweep/route.ts`; unit `area:cron-classroom-sweep#1`, note `area-cron-classroom-sweep-1.md`.
//!
//! Every five minutes: [`sweep_classroom`], then the stamp that lets the switch be turned on.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_db::DbError;
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use js_compat::text;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::config::{ClassroomMode, read_classroom_config_fresh, stamp_classroom_sweep};
use crate::sweep::{SweepResult, sweep_classroom};

const PATH: &str = "/api/cron/classroom-sweep";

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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    #[serde(flatten)]
    result: SweepResult,
    kill_all: bool,
}

/// `None`: the stamp found no column to write. TypeScript tells that by the message (`classroom_config" does not exist`), which
/// [`DbError`] does not show; of the statements here only the stamp's can end with that text.
async fn run(cx: &Cx) -> Result<Option<Answer>, DbError> {
    let config = read_classroom_config_fresh(&cx.db).await;
    // Only a switch that was read as off ends live sessions, never one that could not be read.
    let kill_all = config.read_ok && config.mode == ClassroomMode::Off;
    let result = sweep_classroom(cx, kill_all).await?;
    match stamp_classroom_sweep(&cx.db).await {
        Err(error) if error.sqlstate().as_deref() == Some("42703") => Ok(None),
        stamped => stamped.map(|()| Some(Answer { result, kill_all })),
    }
}

/// The `catch` of the route and, past it, of `route()`.
fn refused(error: &DbError) -> Response {
    // No classroom tables yet: `scripts/classroom-ddl.mjs` has not reached this database.
    if error.sqlstate().as_deref() == Some("42P01") {
        return no_tables();
    }
    let info = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = [("op", "route.unhandled"), ("path", PATH), ("method", "GET")];
    let context = context.map(|(name, value)| (name.to_owned(), Value::from(value)));
    log_error(info, Map::from_iter(context));
    ApiError::internal().into_response()
}

fn no_tables() -> Response {
    Json(json!({ "tables": false })).into_response()
}

async fn classroom_sweep(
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
    // A caller that hangs up (curl after 900 s) must not stop the run half way and leave it unstamped.
    let answer = db.run_to_end(async move { run(&cx).await }).await;
    Ok(match answer {
        Ok(Some(answer)) => Json(answer).into_response(),
        Ok(None) => no_tables(),
        Err(error) => refused(&error),
    })
}

/// HEAD is a 405 and starts nothing: Next would run the whole job for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(classroom_sweep)))
}
