//! `src/lib/classroom/sweep.ts`; unit `area:cron-classroom-sweep#1`, note `area-cron-classroom-sweep-1.md`.
//!
//! One pass: the sessions nobody finished are ended, then each tidy-up runs on its own.
//!
//! Every time is compared in SQL against `now() AT TIME ZONE 'UTC'`: the columns hold UTC without a zone.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, LockKey, TxOptions};
use serde::Serialize;
use serde_json::{Map, Value};
use sqlx::postgres::PgQueryResult;

use crate::budget::BUDGET_LOCK;
use crate::constants::LIMITS;
use crate::feedback::build_pending_feedback;
use crate::own_voice::{QUEUE_BUDGET, reconcile_voices};
use crate::quiet_error::quiet_error;

/// A live session this long past its end is abandoned.
pub const ABANDON_AFTER_S: f64 = 120.0;

/// A pronunciation score, or a turn, still unfinished this long never will be.
pub const ASSESS_STALE_S: f64 = 120.0;

/// The reports one pass builds.
const REPORTS_PER_RUN: i64 = 5;

/// `{ maxWait: 5_000, timeout: 30_000 }`.
const END_WAIT: Duration = Duration::from_secs(5);
const END_LIMIT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepResult {
    pub ended: u64,
    pub assess_failed: u64,
    pub turns_failed: u64,
    pub invites_expired: u64,
    pub erased: u64,
    pub reports: u64,
    pub voices_erased: u64,
}

/// `sweepClassroom`. It stops half way only when the future is dropped: run it inside [`Db::run_to_end`].
///
/// # Errors
/// Only when the sessions could not be ended. A tidy-up that fails is logged and counts as 0.
pub async fn sweep_classroom(cx: &Cx, kill_all: bool) -> Result<SweepResult, DbError> {
    let db = &cx.db;
    let ended = end_due(db, kill_all).await?;

    let assess = sqlx::query(
        r#"UPDATE "ClassroomTurn" SET "assessStatus" = 'failed', "updatedAt" = (now() AT TIME ZONE 'UTC')
     WHERE "assessStatus" = 'pending' AND "updatedAt" < (now() AT TIME ZONE 'UTC') - make_interval(secs => $1)"#,
    )
    .bind(ASSESS_STALE_S)
    .execute(db.one_write())
    .await;
    let assess_failed = rows("assess", assess);

    // After `assess`, which moves `updatedAt`: a turn that is both waits for the next pass.
    let turns = sqlx::query(
        r#"UPDATE "ClassroomTurn" SET "status" = 'failed', "updatedAt" = (now() AT TIME ZONE 'UTC')
     WHERE "status" = 'processing' AND "updatedAt" < (now() AT TIME ZONE 'UTC') - make_interval(secs => $1)"#,
    )
    .bind(ASSESS_STALE_S)
    .execute(db.one_write())
    .await;
    let turns_failed = rows("turns", turns);

    // The code goes; the seat stays for the teacher to invite again.
    let invites = sqlx::query(
        r#"UPDATE "ClassroomEnrollment" SET "inviteCode" = NULL, "updatedAt" = (now() AT TIME ZONE 'UTC')
     WHERE "status" = 'invited' AND "inviteCode" IS NOT NULL AND "inviteExpiresAt" < (now() AT TIME ZONE 'UTC')"#,
    )
    .execute(db.one_write())
    .await;
    let invites_expired = rows("invites", invites);

    let days = LIMITS.removed_retention_days;
    // Sessions, reports and plans go with the seat (cascades).
    let seats = sqlx::query(
        r#"DELETE FROM "ClassroomEnrollment"
     WHERE "status" = 'removed' AND "removedAt" < (now() AT TIME ZONE 'UTC') - make_interval(days => $1::int4)"#,
    )
    .bind(days)
    .execute(db.one_write())
    .await;
    let seats = rows("erase-seats", seats);
    // A teacher's own test sessions belong to no seat.
    let tests = sqlx::query(
        r#"DELETE FROM "ClassroomSession"
     WHERE "testerId" IS NOT NULL AND "status" = 'ended' AND "endedAt" < (now() AT TIME ZONE 'UTC') - make_interval(days => $1::int4)"#,
    )
    .bind(days)
    .execute(db.one_write())
    .await;
    let tests = rows("erase-tests", tests);
    // A learner who withdrew and has no seat left.
    let learners = sqlx::query(
        r#"DELETE FROM "ClassroomLearner" l
     WHERE l."withdrawnAt" < (now() AT TIME ZONE 'UTC') - make_interval(days => $1::int4)
       AND NOT EXISTS (SELECT 1 FROM "ClassroomEnrollment" e WHERE e."learnerId" = l."id")"#,
    )
    .bind(days)
    .execute(db.one_write())
    .await;
    let learners = rows("erase-learners", learners);

    // Own voices at Soniox that no row holds. In every mode: an erasure never waits for the classroom to be open.
    let voices_erased = match reconcile_voices(cx, DbTime::now(), QUEUE_BUDGET).await {
        Ok(done) => done.deleted,
        Err(error) => {
            let code = match &error {
                Error::Db(error) => Some(("DbError", error.sqlstate())),
                _ => None,
            };
            let (name, code) = code.unwrap_or(("Error", None));
            failed("voices", name, code.as_deref());
            0
        }
    };

    // Reports nobody built yet.
    let reports = match build_pending_feedback(cx, REPORTS_PER_RUN, DbTime::now()).await {
        Ok(ready) => u64::from(ready),
        Err(error) => {
            failed("reports", "DbError", error.sqlstate().as_deref());
            0
        }
    };

    Ok(SweepResult {
        ended,
        assess_failed,
        turns_failed,
        invites_expired,
        erased: seats + tests + learners,
        reports,
        voices_erased,
    })
}

/// Ends the sessions that are due, under the budget lock and then each session's own: the order of every other end.
async fn end_due(db: &Db, kill_all: bool) -> Result<u64, DbError> {
    let options = TxOptions {
        wait: END_WAIT,
        ..TxOptions::limit(END_LIMIT)
    };
    db.transaction_with(options, move |tx| {
        Box::pin(async move {
            tx.lock(&LockKey::extended(BUDGET_LOCK)).await?;
            let due: Vec<String> = sqlx::query_scalar(
                r#"SELECT "id" FROM "ClassroomSession"
                   WHERE "status" = 'live'
                     AND ($1 OR "endsAt" < (now() AT TIME ZONE 'UTC') - make_interval(secs => $2))"#,
            )
            .bind(kill_all)
            .bind(ABANDON_AFTER_S)
            .fetch_all(&mut **tx)
            .await?;
            let mut ended = 0;
            for id in due {
                // A turn either reserved before this end, or sees the session ended.
                let own = format!("eno-classroom-session:{id}");
                tx.lock(&LockKey::extended(own)).await?;
                ended += sqlx::query(
                    r#"UPDATE "ClassroomSession"
                       SET "status" = 'ended',
                           "endedAt" = (now() AT TIME ZONE 'UTC'),
                           "endReason" = CASE WHEN $1 AND "endsAt" > (now() AT TIME ZONE 'UTC') THEN 'kill_switch' ELSE 'abandoned' END,
                           "usedSeconds" = LEAST(GREATEST(0, EXTRACT(EPOCH FROM (LEAST((now() AT TIME ZONE 'UTC'), "endsAt") - "startedAt"))::int), "reservedMinutes" * 60),
                           "updatedAt" = (now() AT TIME ZONE 'UTC')
                       WHERE "id" = $2 AND "status" = 'live'"#,
                )
                .bind(kill_all)
                .bind(id)
                .execute(&mut **tx)
                .await?
                .rows_affected();
            }
            Ok(ended)
        })
    })
    .await
}

/// What one tidy statement changed; 0 when it failed.
fn rows(step: &str, result: Result<PgQueryResult, sqlx::Error>) -> u64 {
    match result {
        Ok(done) => done.rows_affected(),
        Err(error) => {
            failed(step, "DbError", DbError::from(error).sqlstate().as_deref());
            0
        }
    }
}

/// `logError(quietError(e), { op })`: only the kind and the code, since a message can repeat a row.
fn failed(step: &str, name: &str, code: Option<&str>) {
    let op = format!("classroom.sweep.{step}");
    #[cfg(test)]
    tests::note(&op);
    let info = ErrorInfo {
        name: Some(name.to_owned()),
        message: quiet_error(name, code),
        stack: None,
    };
    log_error(info, Map::from_iter([("op".to_owned(), Value::from(op))]));
}

#[cfg(test)]
#[path = "sweep_tests.rs"]
pub(crate) mod tests;
