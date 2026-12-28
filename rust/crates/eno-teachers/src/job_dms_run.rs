//! `src/lib/teachers/job-dms/run.ts`; unit `shared:lib/teachers/job-dms#4`, note `shared-lib_teachers_job-dms-4.md`.

use crate::job_dms_desk::{honour_stop, pause_job_dms, resume_job_dms};
use crate::job_dms_extract::RuleFacts;
use crate::job_dms_gates::MatchTeacher;
use eno_base::teachers_job_dms_constants::{
    JOB_DM_DEFAULT_ON, JOB_DM_RULES, JOBS_DESK_SELLER_ID, JobDmsMode,
};
use eno_base::teachers_job_dms_replies::{is_keep_reply, is_stop_reply, may_be_opt_out};
use eno_core::cx::Error;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_db::sqlx;
use indexmap::IndexMap;
use serde::Serialize;
use std::collections::HashMap;
use std::collections::HashSet;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Job {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ListingRow {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Plan {}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostRow {
    pub id: String,
    pub source: String,
    pub external_key: String,
    pub source_name: String,
    pub title: Option<String>,
    pub url: Option<String>,
    pub apply_text: Option<String>,
    pub posted_at: Option<DbTime>,
    pub received_at: DbTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    Quiet,
    Ceiling,
    NoOperator,
    Busy,
    LockError,
    Deadline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    Shadow,
    Live,
    Dry,
}

#[derive(Clone, Debug)]
pub struct RunResult {
    pub mode: RunMode,
    pub stops: u32,
    pub read: u32,
    pub ready: u32,
    pub held: u32,
    pub dropped: u32,
    pub expired: u32,
    pub teachers: u32,
    pub sent: u32,
    pub shadow: u32,
    pub skipped: u32,
    pub failed: u32,
    pub paused: Option<u32>,
    pub lapsed: Option<u64>,
    pub enrolled: Option<u64>,
    pub stopped: Option<Stopped>,
}

pub async fn read_mode(db: &Db) -> JobDmsMode {
    todo!()
}

pub fn is_quiet(now_ms: i64) -> bool {
    todo!()
}

#[derive(Clone, Debug)]
pub struct Stops {
    pub n: u32,
    /// Whose last word may be an opt-out, or could not be handled: nothing is sent to them, and [`enrol_default_on`] leaves them out.
    ///
    /// [`enrol_default_on`]: crate::job_dms_consent::enrol_default_on
    pub pending: HashSet<Uuid>,
    pub failed: u32,
    pub paused: u32,
    pub lapsed: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Word {
    Stop,
    Keep,
    Pause,
}

fn word_of(reply: &str) -> Option<Word> {
    if is_stop_reply(reply) {
        Some(Word::Stop)
    } else if is_keep_reply(reply) {
        Some(Word::Keep)
    } else {
        may_be_opt_out(reply).then_some(Word::Pause)
    }
}

/// What a teacher said last about the messages.
struct Verdict {
    last: Option<(Word, DbTime)>,
    conversation: String,
    paused: bool,
    on: bool,
}

/// Every answer that still counts, oldest first: after the teacher's own switch-on, 60 days back at most; all of them from a teacher
/// whom eno switched on, or who never chose. Who switched it off is not read.
const REPLIES: &str = r#"SELECT m."conversationId", c."buyerProfileId", m.body, m."createdAt", k."pausedAt" IS NOT NULL, coalesce(k."optIn", false)
      FROM "Message" m
      JOIN "Conversation" c ON c.id = m."conversationId"
      LEFT JOIN "TeacherProfile" t ON t."profileId" = c."buyerProfileId"
      LEFT JOIN "TeacherJobDmConsent" k ON k."profileId" = c."buyerProfileId"
     WHERE c."sellerId" = $1 AND c."listingId" IS NULL AND m."senderProfileId" = c."buyerProfileId" AND m."deletedAt" IS NULL
       AND CASE WHEN k."optIn"
             THEN k."noticeVersion" = $2 OR (m."createdAt" > k."optInAt" AND m."createdAt" > $3)
             ELSE t."profileId" IS NOT NULL AND k."optInAt" IS NULL AND k."withdrawnAt" IS NULL END
     ORDER BY m."createdAt", m.id"#;

const DAY_MS: i64 = 86_400_000;

/// Reads what the teachers answered; the last of stop, keep and "may be an opt-out" decides. It must run before `enrol_default_on`, or a
/// STOP to the invite would be followed by a switch-on.
///
/// # Errors
/// The database's. One teacher's failure is only counted, and the next run tries that answer again.
pub async fn process_stops(db: &Db, operator: Uuid, now: DbTime) -> Result<Stops, Error> {
    let days_ago = |days: i64| DbTime::from_millis(now.millis() - days * DAY_MS);
    let rows: Vec<(String, Uuid, String, DbTime, bool, bool)> = sqlx::query_as(REPLIES)
        .bind(JOBS_DESK_SELLER_ID)
        .bind(JOB_DM_DEFAULT_ON)
        .bind(days_ago(60))
        .fetch_all(db)
        .await
        .map_err(DbError::from)?;
    let mut teachers = IndexMap::new();
    for (conversation, teacher, body, at, paused, on) in rows {
        let verdict = teachers.entry(teacher).or_insert_with(|| Verdict {
            last: None,
            conversation: conversation.clone(),
            paused,
            on,
        });
        if let Some(word) = word_of(&body) {
            verdict.last = Some((word, at));
            verdict.conversation = conversation;
        }
    }
    let mut stops = Stops {
        n: 0,
        pending: HashSet::new(),
        failed: 0,
        paused: 0,
        lapsed: 0,
    };
    for (teacher, verdict) in teachers {
        let Some((word, at)) = verdict.last else {
            continue;
        };
        let thread = &verdict.conversation;
        let done = match word {
            Word::Stop => honour_stop(db, teacher, operator, thread, at, now)
                .await
                .map(|stopped| stops.n += u32::from(stopped)),
            Word::Pause => {
                stops.pending.insert(teacher);
                if !verdict.on || verdict.paused {
                    continue;
                }
                pause_job_dms(db, teacher, operator, thread, at, now)
                    .await
                    .map(|paused| stops.paused += u32::from(paused))
            }
            Word::Keep if verdict.paused => resume_job_dms(db, teacher, now)
                .await
                .map(|_| ())
                .map_err(Error::from),
            Word::Keep => continue,
        };
        if let Err(error) = done {
            stops.failed += 1;
            stops.pending.insert(teacher);
            tracing::error!(%error, profile_id = %teacher, "[job-dms] reply");
        }
    }
    // A pause that nobody lifted is a withdrawal; the teacher was told so when it began.
    let lapsed = sqlx::query(
        r#"UPDATE "TeacherJobDmConsent" SET "optIn" = false, "withdrawnAt" = $1, "pausedAt" = NULL, "updatedAt" = $1
            WHERE "optIn" AND "pausedAt" < $2"#,
    )
    .bind(now)
    .bind(days_ago(JOB_DM_RULES.pause_to_withdraw_days))
    .execute(db.one_write())
    .await
    .map_err(DbError::from)?;
    stops.lapsed = lapsed.rows_affected();
    Ok(stops)
}

pub fn text_sig(text: &str) -> String {
    todo!()
}

pub const PURGED_TEXT: &str = "[deleted]";

pub async fn purge_job_posts(db: &Db, now: DbTime) -> Result<(), Error> {
    todo!()
}

pub fn job_from_post(p: &PostRow, f: Option<&RuleFacts>) -> Option<Job> {
    todo!()
}

pub fn job_from_listing(l: &ListingRow) -> Option<Job> {
    todo!()
}

pub fn plan_for(
    t: &MatchTeacher,
    jobs: &[Job],
    offered: &HashSet<String>,
    emailed: &HashSet<String>,
    now: DbTime,
    linkedin_ids: &HashMap<String, Vec<String>>,
) -> Plan {
    todo!()
}

#[derive(Clone)]
pub struct RunLock {
    pub token: String,
}

/// Its secret must not reach a log.
impl std::fmt::Debug for RunLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunLock").finish_non_exhaustive()
    }
}

impl RunLock {
    pub async fn release(self, db: &Db) {
        todo!()
    }
}

pub async fn take_job_dms_run_lock(db: &Db, now: DbTime) -> Result<Option<RunLock>, DbError> {
    todo!()
}

pub async fn run_job_dms(db: Db, dry_run: bool, now: Option<DbTime>) -> Result<RunResult, Error> {
    todo!()
}

#[cfg(test)]
#[path = "job_dms_run_tests.rs"]
mod tests;
