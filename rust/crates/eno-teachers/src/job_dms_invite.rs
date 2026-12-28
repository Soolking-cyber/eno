//! `src/lib/teachers/job-dms/invite.ts`; unit `area:cron-job-dms-invite#1`, note `area-cron-job-dms-invite-1.md`.
//!
//! The one bell that tells a teacher that eno sends matching jobs in its chat, and where to switch that off. In the app only: no web
//! push, ever (the permission was given for messages, and /privacy says "in the app only").
//!
//! ⛔ Never twice: `invitedAt` is claimed first, under the teacher's lock, and the bell is written in the same transaction. Whatever goes
//! wrong, a teacher gets no bell rather than two.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;
use std::time::Duration;

use eno_base::teachers_constants::HOME_HIDDEN_TEACHER_LISTING_IDS;
use eno_db::{Db, DbError, DbTime, Isolation, Tx, TxOptions, cuid};
use serde::Deserialize;
use uuid::Uuid;

use crate::job_dms_consent::lock_job_dm_teacher;

pub const INVITE_TYPE: &str = "teacher_jobs_invite";

pub const INVITE_URL: &str = "/teachers/job-messages";

/// The rest waits for the next day's run.
pub const INVITE_MAX_PER_RUN: usize = 200;

/// `JOB_DM_DEFAULT_ON`: the notice version of a switch that eno turned on. A teacher's own switch-on has another one.
const DEFAULT_ON: &str = "default-on-2026-10-21";

/// `JOB_DM_TX_OPTS`.
const CLAIM: TxOptions = TxOptions {
    isolation: Isolation::ReadCommitted,
    limit: Duration::from_secs(10),
    wait: Duration::from_secs(5),
    idle: None,
};

/// `INVITE_TITLE` and `INVITE_BODY`, exported.
#[derive(Deserialize)]
struct Words {
    title: String,
    body: String,
}

/// `None` only if the file is broken; it is compiled in, and a test reads it.
static WORDS: LazyLock<Option<Words>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/job-dms-invite.json")).ok()
});

/// 21:00 to 08:00 in Vietnam, which is UTC+7 all year.
pub fn invite_is_quiet(now_ms: i64) -> bool {
    const HOUR: i64 = 3_600_000;
    let hour = now_ms.saturating_add(7 * HOUR).rem_euclid(24 * HOUR) / HOUR;
    !(8..21).contains(&hour)
}

/// `defaultOnTeacherWhere`: a live profile on a live listing, never the owner's demo one ($1).
macro_rules! live {
    ($select:literal, $($rest:literal),+) => {
        concat!(
            $select,
            r#" FROM public."TeacherProfile" tp JOIN public."Listing" l ON l.id = tp."listingId"
               WHERE tp.status = 'live' AND l.status = 'active' AND l.verified AND l.id <> ALL($1) "#,
            $($rest),+
        )
    };
}

/// `inviteCandidateWhere`: of those, who was never told and never chose ($2 = eno's own switch-on).
macro_rules! candidates {
    ($select:literal, $rest:literal) => {
        live!(
            $select,
            r#"AND NOT EXISTS (SELECT 1 FROM public."TeacherJobDmConsent" c
                                WHERE c."profileId" = tp."profileId"
                                  AND NOT (c."invitedAt" IS NULL AND c."withdrawnAt" IS NULL
                                           AND coalesce(c."noticeVersion", $2) = $2)) "#,
            $rest
        )
    };
}

pub async fn count_invite_candidates(db: &Db) -> Result<i64, DbError> {
    let count = sqlx::query_scalar(candidates!("SELECT count(*)", ""))
        .bind(&HOME_HIDDEN_TEACHER_LISTING_IDS[..])
        .bind(DEFAULT_ON)
        .fetch_one(db)
        .await?;
    Ok(count)
}

/// The next `take` teachers, the oldest profile first.
pub async fn load_invite_candidates(db: &Db, take: i64) -> Result<Vec<Uuid>, DbError> {
    let profiles = sqlx::query_scalar(candidates!(
        r#"SELECT tp."profileId""#,
        r#"ORDER BY tp."createdAt", tp.id LIMIT $3"#
    ))
    .bind(&HOME_HIDDEN_TEACHER_LISTING_IDS[..])
    .bind(DEFAULT_ON)
    .bind(take)
    .fetch_all(db)
    .await?;
    Ok(profiles)
}

/// Claims the teacher's one invite and writes its bell. `true` only for the call that did; `false` when the teacher was told or used the
/// switch meanwhile, or is no longer live. After an error nothing is written.
pub async fn claim_and_invite(db: &Db, profile: Uuid) -> Result<bool, DbError> {
    db.transaction_with(CLAIM, move |tx| {
        Box::pin(async move {
            lock_job_dm_teacher(tx, profile).await?;
            claim_locked(tx, profile).await
        })
    })
    .await
}

/// The claim itself. ⛔ The caller holds the teacher's lock in `tx`.
async fn claim_locked(tx: &mut Tx<'_>, profile: Uuid) -> Result<bool, DbError> {
    let words = WORDS
        .as_ref()
        .ok_or_else(|| sqlx::Error::Protocol("job-dms-invite.json cannot be read".to_owned()))?;
    let live: Option<bool> = sqlx::query_scalar(live!("SELECT true", r#"AND tp."profileId" = $2"#))
        .bind(&HOME_HIDDEN_TEACHER_LISTING_IDS[..])
        .bind(profile)
        .fetch_optional(&mut **tx)
        .await?;
    if live.is_none() {
        return Ok(false);
    }
    let now = DbTime::now();
    let inserted = sqlx::query(
        r#"INSERT INTO public."TeacherJobDmConsent" ("profileId", "invitedAt", "updatedAt") VALUES ($1, $2, $2) ON CONFLICT DO NOTHING"#,
    )
    .bind(profile)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() != 1 {
        let claimed = sqlx::query(
            r#"UPDATE public."TeacherJobDmConsent" SET "invitedAt" = $2, "updatedAt" = $2
                WHERE "profileId" = $1 AND "invitedAt" IS NULL AND "withdrawnAt" IS NULL
                  AND ("noticeVersion" IS NULL OR "noticeVersion" = $3)"#,
        )
        .bind(profile)
        .bind(now)
        .bind(DEFAULT_ON)
        .execute(&mut **tx)
        .await?;
        if claimed.rows_affected() != 1 {
            return Ok(false);
        }
    }
    sqlx::query(
        r#"INSERT INTO public."Notification" (id, "recipientId", type, title, body, url, read, "createdAt") VALUES ($1, $2, $3, $4, $5, $6, false, $7)"#,
    )
    .bind(cuid())
    .bind(profile)
    .bind(INVITE_TYPE)
    .bind(&words.title)
    .bind(&words.body)
    .bind(INVITE_URL)
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?;
    Ok(true)
}
