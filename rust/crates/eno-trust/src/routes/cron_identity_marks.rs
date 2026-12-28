//! `src/app/api/cron/identity-marks/route.ts`; unit `area:cron-identity-marks#1`, note `area-cron-identity-marks-1.md`.
//!
//! The "Identity verified" tick on a teacher's card, worked out anew at 00:05 in Vietnam: a document lapses at midnight without anybody
//! doing anything. What it does is [`reconcile_identity_marks`]; here is who may start it, and what the timer reads.
//!
//! ⛔ Nothing here may send a notice: never the whole `reconcile_identities`, which moves trust and enforcement.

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

use crate::compliance_identity_effects::SiteEffects;
use crate::compliance_identity_reconcile::{MarksResult, reconcile_identity_marks};

const PATH: &str = "/api/cron/identity-marks";

/// `readDryRun(url, true)` of `route()`. Whoever types something with "dry" in it that is not understood gets a 400, never a real run.
fn read_dry_run(query: &str) -> Result<bool, ApiError> {
    let mut dry = false;
    // `parse_query` takes one `?` off the front; a second one belongs to the first name, as in `new URL(url).searchParams`.
    for (name, value) in js_compat::url::parse_query(&format!("?{query}")) {
        let name = name.to_ascii_lowercase();
        if !name.contains("dry") {
            continue;
        }
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        match text::trim(&value).to_ascii_lowercase().as_str() {
            "0" | "false" | "no" if known => {}
            "1" | "true" | "yes" if known => dry = true,
            _ => return Err(ApiError::bad_request()),
        }
    }
    Ok(dry)
}

/// The counts come first: `eno-cron.sh` keeps 200 bytes of the answer.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Clean<'a> {
    ok: bool,
    #[serde(flatten)]
    marks: &'a MarksResult,
    checked_at: DbTime,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Partial {
    ok: bool,
    error: &'static str,
    failed: usize,
    checked: usize,
    changed: usize,
    purged: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    shown: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dry_run: Option<bool>,
}

/// `eno-cron.sh` fails on anything but 200, so the timer stays red until a run finishes clean.
fn answer(marks: &MarksResult, checked_at: DbTime) -> Response {
    if marks.failed == 0 {
        let body = Clean {
            ok: true,
            marks,
            checked_at,
        };
        return Json(body).into_response();
    }
    let body = Partial {
        ok: false,
        error: "partial_failure",
        failed: marks.failed,
        checked: marks.checked,
        changed: marks.changed,
        purged: marks.purged,
        shown: marks.shown,
        dry_run: marks.dry_run,
    };
    (StatusCode::INTERNAL_SERVER_ERROR, Json(body)).into_response()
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

async fn identity_marks(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    let dry_run = read_dry_run(query.as_deref().unwrap_or_default())?;
    let db = cx.db.clone();
    // A caller that hangs up must not stop the run between a card and the refresh of its pages.
    let run = db.run_to_end(async move {
        let effects = SiteEffects(cx.db.clone());
        Ok::<_, Error>(reconcile_identity_marks(&cx, &effects, DbTime::now(), dry_run).await)
    });
    let marks = run.await.map_err(|error| unhandled(&error))?;
    Ok(answer(&marks, DbTime::now()))
}

/// HEAD is a 405 and starts nothing: Next would run the whole job for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(identity_marks)))
}

#[cfg(test)]
#[path = "cron_identity_marks_tests.rs"]
mod tests;
