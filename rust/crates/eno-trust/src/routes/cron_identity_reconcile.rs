//! `src/app/api/cron/identity-reconcile/route.ts`; unit `area:cron-identity-reconcile#1`, note `area-cron-identity-reconcile-1.md`.
//!
//! Everybody with an identity row, recomputed at 09:05 in Vietnam: the status, the trust it carries, the enforcement built on that and a
//! teacher's pages. What it does is [`reconcile_identities`]; here is who may start it, and what the timer reads.
//!
//! ⚠️ It can send notices, so never at night, and by the timer of one app only on a day.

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
use crate::compliance_identity_reconcile::{
    MarksResult, ReconcilePreview, ReconcileResult, reconcile_identities,
};

const PATH: &str = "/api/cron/identity-reconcile";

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
    counts: &'a ReconcileResult,
    checked_at: DbTime,
}

/// The same counts with `failed` in front of them.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Partial<'a> {
    ok: bool,
    error: &'static str,
    failed: usize,
    checked: usize,
    recomputed: usize,
    changed: usize,
    illegal: usize,
    trust_moved: usize,
    purged: usize,
    marks: MarksResult,
    #[serde(skip_serializing_if = "Option::is_none")]
    dry_run: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mismatched: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    teachers: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    profiles: Option<&'a [ReconcilePreview]>,
}

/// `eno-cron.sh` fails on anything but 200, so the timer stays red until a run finishes clean. A refused status (`illegal`) is only told.
fn answer(counts: &ReconcileResult, checked_at: DbTime) -> Response {
    if counts.failed == 0 {
        let body = Clean {
            ok: true,
            counts,
            checked_at,
        };
        return Json(body).into_response();
    }
    let body = Partial {
        ok: false,
        error: "partial_failure",
        failed: counts.failed,
        checked: counts.checked,
        recomputed: counts.recomputed,
        changed: counts.changed,
        illegal: counts.illegal,
        trust_moved: counts.trust_moved,
        purged: counts.purged,
        marks: counts.marks,
        dry_run: counts.dry_run,
        mismatched: counts.mismatched,
        teachers: counts.teachers,
        profiles: counts.profiles.as_deref(),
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

async fn identity_reconcile(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    let dry_run = read_dry_run(query.as_deref().unwrap_or_default())?;
    let db = cx.db.clone();
    // A caller that hangs up must not stop the run between somebody's score and the enforcement that follows from it.
    let run = db.run_to_end(async move {
        let effects = SiteEffects(cx.db.clone());
        reconcile_identities(&cx, &effects, DbTime::now(), dry_run).await
    });
    let counts = run.await.map_err(|error| unhandled(&error))?;
    Ok(answer(&counts, DbTime::now()))
}

/// HEAD is a 405 and starts nothing: Next would run the whole job for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(identity_reconcile)))
}

#[cfg(test)]
#[path = "cron_identity_reconcile_tests.rs"]
mod tests;
