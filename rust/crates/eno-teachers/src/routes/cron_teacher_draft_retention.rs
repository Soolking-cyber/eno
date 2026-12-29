//! `src/app/api/cron/teacher-draft-retention/route.ts`; unit `area:cron-teacher-draft-retention#1`, note `area-cron-teacher-draft-retention-1.md`.
//!
//! Once a day, four retention sweeps: teacher drafts, "Zalo for urgent cover", outcome sessions, sign-in records. ⛔ None depends on
//! another: all four run to their ends, and only then does a failure of one answer 500.
//!
//! Where it differs from TypeScript: HEAD is a 405 and starts nothing (decision 4).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_core::outcome_store::purge_expired_outcome_sessions;
use eno_core::sign_in_record::sweep_sign_in_records;
use eno_db::{Db, DbError, DbTime};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use js_compat::text::trim;
use js_compat::url::parse_query;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::draft::{TEACHER_DRAFT_RETENTION_DAYS, purge_stale_teacher_drafts};
use crate::zalo::{SweepZalo, sweep_zalo};

const PATH: &str = "/api/cron/teacher-draft-retention";

/// `eno-cron.sh` prints only its first 200 bytes: the order of the names is the TypeScript's.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    ok: bool,
    outcome_sessions_purged: u64,
    sign_in_records_purged: u64,
    /// Drafts.
    deleted: u64,
    retention_days: i64,
    zalo: SweepZalo,
    checked_at: DbTime,
}

/// All four at once, each in a task of its own: a failure or a panic in one stops no other. The error is the first in the order drafts,
/// Zalo, outcome sessions, sign-ins, whichever came first in time; the others are dropped.
async fn sweep(db: &Db) -> Result<Answer, DbError> {
    let (for_drafts, for_zalo, for_outcome, for_sign_ins) =
        (db.clone(), db.clone(), db.clone(), db.clone());
    let (drafts, zalo, outcome, sign_ins) = tokio::join!(
        db.run_to_end(async move { purge_stale_teacher_drafts(&for_drafts, DbTime::now()).await }),
        db.run_to_end(async move { sweep_zalo(&for_zalo, DbTime::now()).await }),
        db.run_to_end(async move { purge_expired_outcome_sessions(&for_outcome).await }),
        db.run_to_end(async move { sweep_sign_in_records(&for_sign_ins).await }),
    );
    let (deleted, zalo, outcome_sessions_purged, sign_in_records_purged) =
        (drafts?, zalo?, outcome?, sign_ins?);
    Ok(Answer {
        ok: true,
        outcome_sessions_purged,
        sign_in_records_purged,
        deleted,
        retention_days: TEACHER_DRAFT_RETENTION_DAYS,
        zalo,
        checked_at: DbTime::now(),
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

/// `readDryRun(url, false)`: this job has no dry run, so a request for one is refused and nothing is deleted.
fn asks_for_dry_run(query: &str) -> bool {
    // The `?` is the one `parse_query` drops: a second one is part of the first name, as it is for `new URL`.
    let query = parse_query(&format!("?{query}"));
    query.iter().any(|(name, value)| {
        let name = name.to_ascii_lowercase();
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        let value = trim(value).to_ascii_lowercase();
        name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
    })
}

async fn purge(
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
    // ⛔ A caller that hangs up must not lose the line about an error.
    let db = cx.db.clone();
    let work = async move { Ok(sweep(&cx.db).await.map_err(|error| unhandled(&error))) };
    let answer = db.run_to_end(work).await;
    answer
        .map_err(|error: DbError| unhandled(&error))?
        .map(Json)
}

/// HEAD is a 405 and deletes nothing: Next would run the whole job for it.
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(purge)))
}

#[cfg(test)]
#[path = "cron_teacher_draft_retention_tests.rs"]
mod tests;
