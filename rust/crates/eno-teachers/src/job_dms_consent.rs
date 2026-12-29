//! `src/lib/teachers/job-dms/consent.ts`; unit `shared:lib/teachers/job-dms#1`, note `shared-lib_teachers_job-dms-1.md`.
//!
//! The teacher's switch for job messages, a consent of its own. The row is the evidence: an ON has its time and the notice it was given
//! under, an OFF its time, and the last ON stays readable beside it.
//!
//! ⛔ An OFF is never refused. ⛔ Every write to a row holds [`job_dm_lock_key`], as a message does, so nothing goes out after an OFF; the
//! one exception, [`enrol_default_on`], looks again in each statement. An OFF always leaves a row, and eno never switches such a teacher on.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::fmt;
use std::time::Duration;

use eno_base::teachers_constants::HOME_HIDDEN_TEACHER_LISTING_IDS;
use eno_base::teachers_job_dms_constants::{
    JOB_DM_DEFAULT_ON, JOB_DM_NOTICE_VERSION, JOB_DM_ON_VERSIONS,
};
use eno_db::sqlx::{self, PgExecutor};
use eno_db::{Db, DbError, DbTime, LockKey, Tx, TxOptions};
use eno_session::admin::Own;
use serde::Serialize;
use uuid::Uuid;

/// A row of `TeacherJobDmConsent`.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct ConsentRow {
    pub opt_in: bool,
    pub opt_in_at: Option<DbTime>,
    pub notice_version: Option<String>,
    pub withdrawn_at: Option<DbTime>,
    pub invited_at: Option<DbTime>,
    pub paused_at: Option<DbTime>,
}

/// One lock for a teacher's consent and the messages to them. TypeScript takes the same.
#[must_use]
pub fn job_dm_lock_key(id: Uuid) -> LockKey {
    LockKey::text(format!("teacher-job-dm:{id}"))
}

/// The first statements of a transaction that writes to the teacher or their consent. A message holds the lock for a moment only, so three
/// seconds without it are a fault. The three seconds then hold for every lock of the transaction.
///
/// # Errors
/// The database's; no lock in time is [`eno_db::DbErrorKind::LockNotAvailable`].
pub async fn lock_job_dm_teacher(tx: &mut Tx<'_>, id: Uuid) -> Result<(), DbError> {
    sqlx::query("SELECT set_config('lock_timeout', '3000ms', true)")
        .execute(&mut **tx)
        .await?;
    tx.lock(&job_dm_lock_key(id)).await
}

/// ⛔ Whether the jobs desk may write to this teacher: ON, under a notice that counts, and not paused.
#[must_use]
pub fn job_dm_consented(opt_in: bool, notice: Option<&str>, paused: bool) -> bool {
    opt_in && !paused && notice.is_some_and(|notice| JOB_DM_ON_VERSIONS.contains(&notice))
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobDmState {
    /// The stored switch.
    pub on: bool,
    /// Of the last ON, also after an OFF.
    pub notice_version: Option<String>,
    /// Messages go out: what the switch draws. ON without it is an ON under an old notice, or a paused one.
    pub current: bool,
    /// There is a teacher profile, live or hidden. An ON needs one.
    pub teacher: bool,
    /// Held after an answer that may have asked to stop. Switching it on lifts the pause.
    pub paused: bool,
}

/// `default_on`: eno will switch this teacher on at the next run if they never chose, so it is drawn ON already.
fn state_of(row: Option<&ConsentRow>, teacher: bool, default_on: bool) -> JobDmState {
    let never_chose =
        row.is_none_or(|row| !row.opt_in && row.opt_in_at.is_none() && row.withdrawn_at.is_none());
    if default_on && never_chose {
        return JobDmState {
            on: true,
            notice_version: None,
            current: true,
            teacher,
            paused: false,
        };
    }
    let on = row.is_some_and(|row| row.opt_in);
    let paused = on && row.is_some_and(|row| row.paused_at.is_some());
    let notice_version = row.and_then(|row| row.notice_version.clone());
    JobDmState {
        on,
        current: job_dm_consented(on, notice_version.as_deref(), paused),
        notice_version,
        teacher,
        paused,
    }
}

#[derive(sqlx::FromRow)]
struct OwnRow {
    /// There is a row.
    chosen: bool,
    #[sqlx(flatten)]
    row: ConsentRow,
    teacher: bool,
    may_start: bool,
}

async fn read_own(on: impl PgExecutor<'_>, me: Own) -> Result<JobDmState, DbError> {
    let own: Option<OwnRow> = sqlx::query_as(
        r#"SELECT chosen, "optIn", "optInAt", "noticeVersion", "withdrawnAt", "invitedAt", "pausedAt", teacher, may_start
             FROM public.own_job_messages($1, $2, $3)"#,
    )
    .bind(me.id)
    .bind(me.session)
    .bind(&HOME_HIDDEN_TEACHER_LISTING_IDS[..])
    .fetch_optional(on)
    .await?;
    let Some(own) = own else {
        return Ok(state_of(None, false, false));
    };
    let row = own.chosen.then_some(&own.row);
    Ok(state_of(row, own.teacher, own.may_start))
}

/// The state of this account.
///
/// # Errors
/// The database's.
pub async fn read_job_dm_state(db: &Db, me: Own) -> Result<JobDmState, DbError> {
    read_own(db, me).await
}

#[derive(Debug)]
pub enum SetConsentError {
    /// An ON from a page that showed another notice, or none: 409, and the page loads again.
    NoticeChanged,
    /// An ON from an account without a teacher profile: 404.
    NoTeacherProfile,
    Db(DbError),
}

impl fmt::Display for SetConsentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoticeChanged => f.write_str("notice_changed"),
            Self::NoTeacherProfile => f.write_str("teacher_profile_missing"),
            Self::Db(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for SetConsentError {}

impl From<DbError> for SetConsentError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

/// `JOB_DM_TX_OPTS`.
fn options() -> TxOptions {
    TxOptions {
        wait: Duration::from_secs(5),
        ..TxOptions::limit(Duration::from_secs(10))
    }
}

/// The teacher's switch. `shown`: the version of the notice that the page showed, asked for an ON only. ⛔ The page must have it compiled in,
/// never read from the server.
///
/// # Errors
/// See [`SetConsentError`]; nothing was written.
pub async fn set_job_dm_consent(
    db: &Db,
    me: Own,
    on: bool,
    shown: Option<&str>,
) -> Result<JobDmState, SetConsentError> {
    if on && shown != Some(JOB_DM_NOTICE_VERSION) {
        return Err(SetConsentError::NoticeChanged);
    }
    db.transaction_with(options(), move |tx| {
        Box::pin(async move {
            // It takes the lock of `lock_job_dm_teacher`, and keeps it until the state is read.
            let set: bool =
                sqlx::query_scalar("SELECT public.own_job_messages_set($1, $2, $3, $4)")
                    .bind(me.id)
                    .bind(me.session)
                    .bind(on)
                    .bind(on.then_some(JOB_DM_NOTICE_VERSION))
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(DbError::from)?;
            if !set {
                return Err(SetConsentError::NoTeacherProfile);
            }
            Ok(read_own(&mut **tx, me).await?)
        })
    })
    .await
}

/// ⛔ eno switches the messages on for every live teacher who never chose. How many it was. Never in a dry run.
///
/// Both writes look again at what the read saw, so somebody who switched it off meanwhile stays off, and a second run repeats nothing.
///
/// `not_now`: teachers whose last word may be an opt-out, or whose answer could not be handled in this run (`process_stops`).
///
/// # Errors
/// The database's. The first of the two writes may be saved then.
pub async fn enrol_default_on(
    db: &Db,
    now: DbTime,
    not_now: &HashSet<Uuid>,
) -> Result<u64, DbError> {
    let (own, not_now) = (db.clone(), not_now.clone());
    db.run_to_end(async move {
        let mut ids: Vec<Uuid> = sqlx::query_scalar(
            r#"SELECT tp."profileId" FROM "TeacherProfile" tp
                 JOIN "Listing" l ON l.id = tp."listingId" AND l.status = 'active' AND l.verified
                 LEFT JOIN "TeacherJobDmConsent" c ON c."profileId" = tp."profileId"
                WHERE tp.status = 'live' AND tp."listingId" <> ALL($1)
                  AND (c."profileId" IS NULL OR (NOT c."optIn" AND c."optInAt" IS NULL AND c."withdrawnAt" IS NULL))
                ORDER BY tp.id LIMIT 5000"#,
        )
        .bind(&HOME_HIDDEN_TEACHER_LISTING_IDS[..])
        .fetch_all(&own)
        .await?;
        ids.retain(|id| !not_now.contains(id));
        if ids.is_empty() {
            return Ok(0);
        }
        let made = sqlx::query(
            r#"INSERT INTO "TeacherJobDmConsent" ("profileId", "optIn", "optInAt", "noticeVersion", "updatedAt")
               SELECT id, true, $2, $3, $2 FROM unnest($1::uuid[]) AS ids (id) ON CONFLICT DO NOTHING"#,
        )
        .bind(&ids)
        .bind(now)
        .bind(JOB_DM_DEFAULT_ON)
        .execute(own.one_write())
        .await?;
        // The rows of the invite: no grant yet, and no withdrawal.
        let set = sqlx::query(
            r#"UPDATE "TeacherJobDmConsent" SET "optIn" = true, "optInAt" = $2, "noticeVersion" = $3, "updatedAt" = $2
                WHERE "profileId" = ANY($1) AND NOT "optIn" AND "optInAt" IS NULL AND "withdrawnAt" IS NULL"#,
        )
        .bind(&ids)
        .bind(now)
        .bind(JOB_DM_DEFAULT_ON)
        .execute(own.one_write())
        .await?;
        Ok(made.rows_affected() + set.rows_affected())
    })
    .await
}

#[cfg(test)]
#[path = "job_dms_consent_tests.rs"]
mod tests;
