//! `src/app/api/cron/cover-zalo-invite/route.ts`; unit `area:cron-cover-zalo-invite#1`, note `area-cron-cover-zalo-invite-1.md`.
//!
//! The one-time "Zalo for urgent cover" invite, run by hand: [`crate::zalo_invite`]. The answer stays under 200 bytes
//! (`eno-cron.sh` prints no more) and names no one. A run with failures goes red (500).
//!
//! Where it differs from TypeScript: HEAD is a 405 (decision 4), there is no other edition to skip (decision 1), and a run that the
//! service's stop cuts short is a 500.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_db::DbError;
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use js_compat::text;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::zalo_invite::{InviteRun, Stopped, run_cover_zalo_invite};

const PATH: &str = "/api/cron/cover-zalo-invite";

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

#[derive(Serialize)]
struct Body {
    ok: bool,
    #[serde(flatten)]
    run: InviteRun,
}

/// `busy` and `quiet` are a 200: run it again later.
fn answer(run: InviteRun) -> (StatusCode, Body) {
    let red = run.failed > 0
        || matches!(
            run.stopped,
            Some(Stopped::NoOperator | Stopped::LockError | Stopped::StopsFailed)
        );
    let status = if red {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::OK
    };
    (status, Body { ok: !red, run })
}

/// What `route()` does with an error nobody caught: the log gets the cause, the caller `internal_error`.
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

async fn invite(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    let dry =
        read_dry_run(query.as_deref().unwrap_or_default()).ok_or_else(ApiError::bad_request)?;
    let own = cx.clone();
    // A caller that hangs up (curl after 900 s) stops neither the run nor the line about its error.
    let work = async move {
        Ok::<_, DbError>(
            run_cover_zalo_invite(&own, dry, None)
                .await
                .map_err(|error| unhandled(&error)),
        )
    };
    let run = cx
        .db
        .run_to_end(work)
        .await
        .map_err(|error| unhandled(&error.into()))??;
    let (status, body) = answer(run);
    Ok((status, Json(body)).into_response())
}

/// HEAD is a 405 and starts nothing: Next would run the whole job for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(invite)))
}

#[cfg(test)]
#[path = "cron_cover_zalo_invite_tests.rs"]
mod tests;
