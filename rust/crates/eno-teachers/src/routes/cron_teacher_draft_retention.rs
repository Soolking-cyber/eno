//! `src/app/api/cron/teacher-draft-retention/route.ts`; unit `area:cron-teacher-draft-retention#1`, note `area-cron-teacher-draft-retention-1.md`.
//!
//! The daily end of what is kept for a time: unfinished profiles, what is left of Zalo numbers, browser sessions without a person, and the
//! record of sign-ins. The four are started together, and one that fails stops none of the others.
//!
//! Where it differs from TypeScript: HEAD is a 405 and sweeps nothing (decision 4), and every failure is in the log, not the first alone.

#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use eno_core::cx::Cx;
use eno_core::outcome_store::purge_expired_outcome_sessions;
use eno_core::sign_in_record::sweep_sign_in_records;
use eno_db::{Db, DbError, DbTime, TxOptions};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use js_compat::text;
use serde::Serialize;

use crate::draft::{TEACHER_DRAFT_RETENTION_DAYS, purge_stale_teacher_drafts};
use crate::zalo::{SweepZalo, rehearse_zalo, sweep_zalo};

const PATH: &str = "/api/cron/teacher-draft-retention";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Swept {
    ok: bool,
    outcome_sessions_purged: u64,
    sign_in_records_purged: u64,
    deleted: u64,
    retention_days: i64,
    zalo: SweepZalo,
    checked_at: DbTime,
}

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs. A second `?` belongs
/// to the first name, and `parse_query` takes one away.
fn asks_for_dry_run(query: Option<&str>) -> bool {
    let query = js_compat::url::parse_query(&format!("?{}", query.unwrap_or_default()));
    query.iter().any(|(name, value)| {
        let name = name.to_ascii_lowercase();
        let value = text::trim(value).to_ascii_lowercase();
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
    })
}

async fn run(db: Db) -> Result<Swept, DbError> {
    let (drafts, zalo, outcome, sign_ins) = tokio::join!(
        purge_stale_teacher_drafts(db.one_write(), DbTime::now()),
        sweep_zalo(&db, DbTime::now()),
        purge_expired_outcome_sessions(db.one_write()),
        sweep_sign_in_records(db.one_write()),
    );
    let failed = [
        ("drafts", drafts.as_ref().err()),
        ("zalo", zalo.as_ref().err()),
        ("outcome sessions", outcome.as_ref().err()),
        ("sign-ins", sign_ins.as_ref().err()),
    ];
    for (sweep, error) in failed {
        if let Some(error) = error {
            tracing::error!(%error, sweep, path = PATH, "route.unhandled");
        }
    }
    Ok(Swept {
        ok: true,
        deleted: drafts?,
        zalo: zalo?,
        outcome_sessions_purged: outcome?,
        sign_in_records_purged: sign_ins?,
        retention_days: TEACHER_DRAFT_RETENTION_DAYS,
        checked_at: DbTime::now(),
    })
}

/// The counts of a run now, of which nothing stays.
///
/// # Errors
/// A statement failed.
pub async fn rehearse(cx: &Cx) -> Result<Swept, DbError> {
    let limit = TxOptions::limit(Duration::from_secs(60));
    let run = cx.db.rehearse(limit, |tx| {
        Box::pin(async move {
            Ok(Swept {
                ok: true,
                deleted: purge_stale_teacher_drafts(&mut **tx, DbTime::now()).await?,
                zalo: rehearse_zalo(tx, DbTime::now()).await?,
                outcome_sessions_purged: purge_expired_outcome_sessions(&mut **tx).await?,
                sign_in_records_purged: sweep_sign_in_records(&mut **tx).await?,
                retention_days: TEACHER_DRAFT_RETENTION_DAYS,
                checked_at: DbTime::now(),
            })
        })
    });
    run.await
}

async fn retention(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return ApiError::not_cron().into_response();
    }
    if asks_for_dry_run(query.as_deref()) {
        return ApiError::bad_request().into_response();
    }
    // A caller that gives up does not stop the sweeps half-way.
    match cx.db.run_to_end(run(cx.db.clone())).await {
        Ok(swept) => Json(swept).into_response(),
        Err(_) => ApiError::internal().into_response(),
    }
}

pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(retention)))
}
