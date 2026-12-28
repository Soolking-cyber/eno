//! `src/lib/core/storage-tombstones-sweep.svc.ts`; unit `area:cron-storage-tombstones#1`, note `area-cron-storage-tombstones-1.md`.
//!
//! The daily sweep of the erasure queue `StorageTombstone`: files that an account deletion, a replaced paper or an upload nobody finished
//! left behind.
//!
//! ⛔ A row is an intent, not a verdict. Each is first claimed (its clock, exactly as read, moves an hour on), then judged by the rules of
//! its bucket, and its file goes only when nothing names it. A check that failed is `Unknown` and never deletes. A writer that sets the
//! clock anew meanwhile takes the row out of this run's hands.
//!
//! Where it differs from TypeScript:
//! - Rows due at one moment are taken in `id` order (decision 5).
//! - The lane, the batch size and the time budget are constants: no caller sets them (decision 2).
//! - The papers of a visa are looked up with SQL and not through the REST door, so a missing storage login does not stop that check, only
//!   the delete behind it.
//! - The delete has a time limit, far below the hour of the claim (decision 7). `lastError` has other words after its prefix where the
//!   network or the database failed (decision 15), and where the storage answered something that is not its own JSON.
//! - When the storage names nothing as deleted, it is asked whether the file is there. If it is, the row stays: the login may not delete.
//! - A check of a public file that takes longer than 8 seconds is dropped, not left running.
//! - A service that is told to stop ends the sweep between two rows; the rest stays due.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_db::sqlx::{self, Row, postgres::PgRow};
use eno_db::{DbError, DbTime};
use eno_fetch::storage::{Bucket, StorageError};
use eno_trust::storage_purge::{is_still_referenced, nobody_can_see};
use indexmap::IndexMap;
use js_compat::{json, text};
use serde::Serialize;
use serde_json::Map;
use tokio::time::timeout;

/// `TOMBSTONE_GRACE_MS`: what a new row waits, and how long a claim holds.
const GRACE_MS: i64 = 60 * 60 * 1000;
/// A check that outlives this is unknown, never "nobody names it".
const REF_CHECK_LIMIT: Duration = Duration::from_secs(8);
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const BATCH: i64 = 200;
const MAX_BATCHES: usize = 5;
/// UTF-16 units.
const MESSAGE_LENGTH: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TombstoneSweep {
    pub removed: u64,
    pub dropped: u64,
    pub failed: u64,
    pub skipped: u64,
    /// Still due after this run.
    pub remaining: i64,
    /// Every row of the daily lane, so that a backlog that waits for its next try is seen, too.
    pub queued: i64,
}

/// Counts and times only: a path names a person's paper.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TombstoneStatus {
    pub queued: i64,
    pub due: i64,
    pub failing: i64,
    /// When the oldest row that is due was made. If it gets older from day to day, the queue does not drain.
    pub oldest_due_at: Option<DbTime>,
    pub oldest_queued_at: Option<DbTime>,
    pub by_reason: IndexMap<String, i64>,
    pub checked_at: DbTime,
}

/// The queue as it is, all lanes, without touching it.
pub async fn tombstone_status(cx: &Cx, now: DbTime) -> Result<TombstoneStatus, DbError> {
    let counts = sqlx::query(
        r#"select count(*) as queued, count(*) filter (where "notBefore" < $1) as due, count(*) filter (where attempts > 0) as failing,
             min("createdAt") filter (where "notBefore" < $1) as oldest_due, min("createdAt") as oldest_queued
           from "StorageTombstone""#,
    )
    .bind(now)
    .fetch_one(&cx.db);
    let reasons = sqlx::query(
        r#"select reason, count(*) as n from "StorageTombstone" group by reason order by reason asc"#,
    )
    .fetch_all(&cx.db);
    let (counts, reasons) = tokio::try_join!(counts, reasons)?;
    let by_reason = reasons
        .iter()
        .map(|row| Ok((row.try_get("reason")?, row.try_get("n")?)))
        .collect::<Result<_, sqlx::Error>>()?;
    Ok(TombstoneStatus {
        queued: counts.try_get("queued")?,
        due: counts.try_get("due")?,
        failing: counts.try_get("failing")?,
        oldest_due_at: counts.try_get("oldest_due")?,
        oldest_queued_at: counts.try_get("oldest_queued")?,
        by_reason,
        checked_at: now,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Referenced,
    Unreferenced,
    Unknown,
}

impl Verdict {
    /// Of a check that may have failed.
    fn of<E>(found: Result<bool, E>) -> Self {
        match found {
            Ok(true) => Self::Referenced,
            Ok(false) => Self::Unreferenced,
            Err(_) => Self::Unknown,
        }
    }
}

/// Whether the query, which asks about `path`, finds a row.
async fn finds(cx: &Cx, sql: &'static str, path: &str) -> Result<bool, DbError> {
    let row = sqlx::query(sql).bind(path).fetch_optional(&cx.db).await?;
    Ok(row.is_some())
}

/// Whether a live row still points at the file. Each bucket has its own idea of that.
async fn verdict(cx: &Cx, bucket: &str, path: &str) -> Result<Verdict, Error> {
    Ok(match bucket {
        "listings" | "listing-videos" => public_file(cx, bucket, path).await,
        "visa-documents" => Verdict::of(
            finds(
                cx,
                "select 1 from public.visa_documents where storage_path = $1 limit 1",
                path,
            )
            .await,
        ),
        // A case's papers, or the evidence of an identity check.
        "business-verification" => {
            let case = finds(
                cx,
                r#"select 1 from "SellerVerification" where documents @> jsonb_build_array(jsonb_build_object('path', $1::text)) limit 1"#,
                path,
            );
            let identity = finds(
                cx,
                r"select 1 from identity_verifications
                  where evidence->'documentPath' = to_jsonb($1::text) or evidence->'selfiePath' = to_jsonb($1::text) limit 1",
                path,
            );
            Verdict::of(tokio::try_join!(case, identity).map(|(case, identity)| case || identity))
        }
        "teacher-cvs" => Verdict::of(
            finds(
                cx,
                r#"select 1 from "TeacherPrivate" where "cvPath" = $1 limit 1"#,
                path,
            )
            .await,
        ),
        "teacher-videos" => Verdict::of(
            finds(
                cx,
                r#"select 1 from "TeacherPrivate" where "videoPath" = $1 limit 1"#,
                path,
            )
            .await,
        ),
        "evidence" => evidence_file(cx, path).await.unwrap_or(Verdict::Unknown),
        _ => return Err(Error::Other("unknown_bucket".to_owned())),
    })
}

fn public_url(cx: &Cx, bucket: &str, path: &str) -> Option<String> {
    let host = cx.config.get("NEXT_PUBLIC_SUPABASE_URL")?;
    let host = Some(host.trim_end_matches('/')).filter(|host| !host.is_empty())?;
    Some(format!("{host}/storage/v1/object/public/{bucket}/{path}"))
}

/// One flat name space for everybody: any row of any person that names the file holds it.
async fn public_file(cx: &Cx, bucket: &str, path: &str) -> Verdict {
    let Some(url) = public_url(cx, bucket, path) else {
        return Verdict::Unknown;
    };
    timeout(REF_CHECK_LIMIT, is_still_referenced(cx, &url))
        .await
        .map_or(Verdict::Unknown, Verdict::of)
}

/// `disputes/<report>/<file>` is held by a statement of that case. While the case can still take one, a file nobody attached yet is unknown.
async fn evidence_file(cx: &Cx, path: &str) -> Result<Verdict, Error> {
    let report = path
        .strip_prefix("disputes/")
        .and_then(|rest| rest.split_once('/'))
        .map(|(report, _)| report)
        .filter(|report| !report.is_empty());
    let Some(report) = report else {
        return Ok(Verdict::Unknown);
    };
    // As Prisma's `contains`: `%`, `_` and `\` of the name keep their meaning in LIKE.
    let attached = sqlx::query(
        r#"select 1 from "DisputeMessage" where "reportId" = $1 and images like '%' || $2 || '%' limit 1"#,
    )
    .bind(report)
    .bind(json::stringify(path)?)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    if attached.is_some() {
        return Ok(Verdict::Referenced);
    }
    let case =
        sqlx::query(r#"select status, "evidenceUntil", "resolvedAt" from "Report" where id = $1"#)
            .bind(report)
            .fetch_optional(&cx.db)
            .await
            .map_err(DbError::from)?;
    let Some(case) = case else {
        return Ok(Verdict::Unreferenced);
    };
    let status: String = case.try_get("status").map_err(DbError::from)?;
    let until = case.try_get("evidenceUntil").map_err(DbError::from)?;
    let resolved = case.try_get("resolvedAt").map_err(DbError::from)?;
    let ends = takes_statements_until(&status, until, resolved);
    // ⛔ An hour more: a statement let in at the last moment may not be committed yet, and its row is not to be seen until then.
    // The clock on the wall, not the run's: a run can be long.
    Ok(if ends.saturating_add(GRACE_MS) > DbTime::now().millis() {
        Verdict::Unknown
    } else {
        Verdict::Unreferenced
    })
}

/// When the case stopped, or stops, taking statements: its window closes, or it was resolved before that.
fn takes_statements_until(status: &str, until: Option<DbTime>, resolved: Option<DbTime>) -> i64 {
    let until = until.map_or(0, DbTime::millis);
    match resolved {
        Some(resolved) if status != "open" => until.min(resolved.millis()),
        _ => until,
    }
}

struct Due {
    id: String,
    bucket: String,
    path: String,
    attempts: i32,
    not_before: DbTime,
}

impl Due {
    fn read(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            bucket: row.try_get("bucket")?,
            path: row.try_get("path")?,
            attempts: row.try_get("attempts")?,
            not_before: row.try_get("notBefore")?,
        })
    }

    /// Moves the row's clock from `from` to `to`; `false` if a writer has set it anew.
    async fn hold(&self, cx: &Cx, from: DbTime, to: DbTime) -> Result<bool, DbError> {
        let held = sqlx::query(
            r#"update "StorageTombstone" set "notBefore" = $1 where id = $2 and "notBefore" = $3"#,
        )
        .bind(to)
        .bind(&self.id)
        .bind(from)
        .execute(cx.db.one_write())
        .await?;
        Ok(held.rows_affected() == 1)
    }

    /// Settled: the row goes, unless a writer has set its clock anew.
    async fn delete(&self, cx: &Cx, lease: DbTime) -> Result<(), DbError> {
        sqlx::query(r#"delete from "StorageTombstone" where id = $1 and "notBefore" = $2"#)
            .bind(&self.id)
            .bind(lease)
            .execute(cx.db.one_write())
            .await?;
        Ok(())
    }

    /// Judges a claimed row and does what the verdict says.
    async fn settle(&self, cx: &Cx, lease: DbTime) -> Result<Settled, Error> {
        match verdict(cx, &self.bucket, &self.path).await? {
            Verdict::Unknown => return Err(Error::Other("reference_check_failed".to_owned())),
            Verdict::Referenced => {
                self.delete(cx, lease).await?;
                return Ok(Settled::Dropped);
            }
            Verdict::Unreferenced => {}
        }
        // ⛔ Once more right before the file goes: a verdict from before a writer's new intent must not delete its new file.
        if !self.hold(cx, lease, lease).await? {
            return Ok(Settled::Skipped);
        }
        let Some(storage) = &cx.storage else {
            let why = "Supabase admin not configured: set NEXT_PUBLIC_SUPABASE_URL and SUPABASE_SECRET_KEY";
            return Err(Error::Other(why.to_owned()));
        };
        let files = storage.bucket(&self.bucket);
        let mut deleted = Vec::new();
        files.remove(&[&self.path], &mut deleted).await?;
        if deleted.is_empty() && !self.is_gone(cx, &files).await? {
            return Err(Error::Other(
                "storage_remove_failed: the file is still there".to_owned(),
            ));
        }
        self.delete(cx, lease).await?;
        Ok(Settled::Removed)
    }

    /// Asked when the storage deleted nothing: the file was gone already, which is what this is for, or the login may not delete it.
    /// ⚠️ A login that cannot see a private file either is told that there is none.
    async fn is_gone(&self, cx: &Cx, files: &Bucket<'_>) -> Result<bool, Error> {
        Ok(match self.bucket.as_str() {
            "listings" | "listing-videos" => {
                let url = public_url(cx, &self.bucket, &self.path)
                    .ok_or_else(|| Error::Other("reference_check_failed".to_owned()))?;
                nobody_can_see(cx, &url).await?
            }
            _ => !files.exists(&self.path).await?,
        })
    }

    /// Keeps the row for another day, with what went wrong.
    async fn back_off(&self, cx: &Cx, lease: DbTime, until: DbTime, error: &Error) {
        let kept = sqlx::query(
            r#"update "StorageTombstone" set attempts = attempts + 1, "lastError" = $1, "notBefore" = $2 where id = $3 and "notBefore" = $4"#,
        )
        .bind(last_error(error))
        .bind(until)
        .bind(&self.id)
        .bind(lease)
        .execute(cx.db.one_write())
        .await;
        if let Err(error) = kept {
            let error = ErrorInfo {
                name: None,
                message: DbError::from(error).to_string(),
                stack: None,
            };
            let op = ("op".to_owned(), "storage-tombstones.mark-failed".into());
            log_error(error, Map::from_iter([op]));
        }
        // ⛔ Never the path, which names a person. The storage's own words can hold it: they are in the row, not here.
        tracing::error!(
            bucket = self.bucket,
            id = self.id,
            %error,
            "[storage-tombstones] not finished — backed off"
        );
    }
}

enum Settled {
    Removed,
    Dropped,
    Skipped,
}

fn last_error(error: &Error) -> String {
    let message = match error {
        Error::Storage(StorageError::Answered { message, .. }) => {
            format!("storage_remove_failed: {message}")
        }
        Error::Storage(error) => format!("storage_remove_failed: {error}"),
        other => other.to_string(),
    };
    text::utf16_truncate(&message, MESSAGE_LENGTH)
}

/// 1, 2, 4 … days, at most 30. The timer is daily: with hours, 200 rows that never succeed would stand first in line every day.
fn retry_in(attempts: i32) -> i64 {
    DAY_MS * (1_i64 << attempts.clamp(0, 5)).min(30)
}

fn after(now: DbTime, millis: i64) -> DbTime {
    DbTime::from_millis(now.millis().saturating_add(millis)).unwrap_or(now)
}

/// Settles what is due, except the photos of dead stock: their own job takes those, and they must never stand before an account's erasure.
///
/// Call it inside `Db::run_to_end`. A failure is never lost: it stays in its row. An error is one of the queue itself; the rows before it are
/// settled.
pub async fn sweep_tombstones(cx: &Cx, now: DbTime) -> Result<TombstoneSweep, DbError> {
    let lease = after(now, GRACE_MS);
    let mut sweep = TombstoneSweep::default();
    'run: for _ in 0..MAX_BATCHES {
        let rows = sqlx::query(
            r#"select id, bucket, path, attempts, "notBefore" from "StorageTombstone"
               where "notBefore" < $1 and reason <> 'dead_stock' order by "notBefore" asc, id asc limit $2"#,
        )
        .bind(now)
        .bind(BATCH)
        .fetch_all(&cx.db)
        .await?;
        let last = rows.len() < usize::try_from(BATCH).unwrap_or(usize::MAX);
        for row in &rows {
            if cx.db.is_stopping() {
                break 'run;
            }
            let due = Due::read(row)?;
            if !due.hold(cx, due.not_before, lease).await? {
                sweep.skipped += 1;
                continue;
            }
            match due.settle(cx, lease).await {
                Ok(Settled::Removed) => sweep.removed += 1,
                Ok(Settled::Dropped) => sweep.dropped += 1,
                Ok(Settled::Skipped) => sweep.skipped += 1,
                Err(error) => {
                    sweep.failed += 1;
                    let until = after(now, retry_in(due.attempts));
                    due.back_off(cx, lease, until, &error).await;
                }
            }
        }
        if last {
            break;
        }
    }
    let left = sqlx::query(
        r#"select count(*) filter (where "notBefore" < $1) as remaining, count(*) as queued
           from "StorageTombstone" where reason <> 'dead_stock'"#,
    )
    .bind(now)
    .fetch_one(&cx.db)
    .await?;
    sweep.remaining = left.try_get("remaining")?;
    sweep.queued = left.try_get("queued")?;
    Ok(sweep)
}

#[cfg(test)]
#[path = "storage_tombstones_sweep_svc_tests.rs"]
pub(crate) mod tests;
