//! `src/app/api/cron/job-dms-invite/route.ts`; unit `area:cron-job-dms-invite#1`, note `area-cron-job-dms-invite-1.md`.
//!
//! The daily job that tells each live teacher once about job messages; who, and why never twice: [`crate::job_dms_invite`].
//!
//! ⛔ One teacher's error never stops the run: a claim that fails wrote nothing. It is counted, and the unit goes red (500) at the end.
//! The answer stays under 200 bytes (`eno-cron.sh` prints no more) and names no one.
//!
//! Where it differs from TypeScript: HEAD is a 405 (decision 4), and a run that the service's stop cuts short is a 500.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use js_compat::text;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::job_dms_invite::{
    INVITE_MAX_PER_RUN, claim_and_invite, count_invite_candidates, invite_is_quiet,
    load_invite_candidates,
};

const PATH: &str = "/api/cron/job-dms-invite";
const MOST: i64 = INVITE_MAX_PER_RUN as i64;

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

/// What a run asks of the clock and the database.
trait Desk: Sync {
    fn now_ms(&self) -> i64;
    fn is_stopping(&self) -> bool;
    fn count(&self) -> impl Future<Output = Result<i64, DbError>> + Send;
    fn load(&self) -> impl Future<Output = Result<Vec<Uuid>, DbError>> + Send;
    fn claim(&self, profile: Uuid) -> impl Future<Output = Result<bool, DbError>> + Send;
}

impl Desk for Db {
    fn now_ms(&self) -> i64 {
        DbTime::now().millis()
    }
    fn is_stopping(&self) -> bool {
        self.is_stopping()
    }
    async fn count(&self) -> Result<i64, DbError> {
        count_invite_candidates(self).await
    }
    async fn load(&self) -> Result<Vec<Uuid>, DbError> {
        load_invite_candidates(self, MOST).await
    }
    async fn claim(&self, profile: Uuid) -> Result<bool, DbError> {
        claim_and_invite(self, profile).await
    }
}

/// The status and the body.
type Answer = (StatusCode, Value);

/// `None`: the service stops, and teachers are left who were not looked at.
async fn run(desk: &impl Desk, dry: bool) -> Result<Option<Answer>, DbError> {
    let quiet = invite_is_quiet(desk.now_ms());
    let eligible = desk.count().await?;
    if dry {
        let would_invite = if quiet { 0 } else { eligible.min(MOST) };
        let body = json!({ "ok": true, "dryRun": true, "eligible": eligible, "wouldInvite": would_invite, "quiet": quiet });
        return Ok(Some((StatusCode::OK, body)));
    }
    if quiet {
        let body = json!({ "ok": true, "invited": 0, "left": eligible, "stopped": "quiet" });
        return Ok(Some((StatusCode::OK, body)));
    }
    let profiles = if eligible == 0 {
        Vec::new()
    } else {
        desk.load().await?
    };
    let full = profiles.len() == INVITE_MAX_PER_RUN;
    let (mut invited, mut skipped, mut failed) = (0_i64, 0_i64, 0_i64);
    let mut stopped = None;
    for profile in profiles {
        if desk.is_stopping() {
            tracing::warn!(
                invited,
                skipped,
                failed,
                "[job-dms-invite] cut short by a stop"
            );
            return Ok(None);
        }
        if invite_is_quiet(desk.now_ms()) {
            stopped = Some("quiet");
            break;
        }
        match desk.claim(profile).await {
            Ok(true) => invited += 1,
            Ok(false) => skipped += 1,
            Err(error) => {
                failed += 1;
                // The id and a code only, never a message, which can quote a query.
                let code = error
                    .sqlstate()
                    .unwrap_or_else(|| format!("{:?}", error.kind()));
                tracing::error!(%profile, error = %code, "[job-dms-invite] teacher failed — run continues");
            }
        }
    }
    // Only a full load, or the quiet hours, leaves anybody over; a teacher whose claim failed is still to be told.
    let more = stopped.is_some() || full;
    let left = if more {
        (eligible - invited - skipped).max(0)
    } else {
        failed
    };
    if more && left > 0 {
        stopped = stopped.or(Some("ceiling"));
    }
    let mut body = json!({ "ok": failed == 0, "invited": invited, "skipped": skipped, "failed": failed, "left": left });
    if let Some(stopped) = stopped {
        body["stopped"] = stopped.into();
    }
    let status = if failed > 0 {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::OK
    };
    Ok(Some((status, body)))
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
    let db = cx.db.clone();
    // A caller that hangs up (curl after 900 s) stops neither the run nor the line about its error.
    let work = async move { Ok(run(&db, dry).await.map_err(|error| unhandled(&error))) };
    match cx
        .db
        .run_to_end(work)
        .await
        .map_err(|error: DbError| unhandled(&error))??
    {
        Some((status, body)) => Ok((status, Json(body)).into_response()),
        None => Err(ApiError::internal()),
    }
}

/// HEAD is a 405 and tells nobody anything: Next would run the whole job for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(invite)))
}

#[cfg(test)]
#[path = "cron_job_dms_invite_tests.rs"]
mod tests;
