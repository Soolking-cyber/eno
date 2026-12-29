//! `src/lib/teachers/job-dms/desk.ts`; unit `shared:lib/teachers/job-dms#1`, note `shared-lib_teachers_job-dms-1.md`.
//!
//! The jobs desk: who writes to the teachers, and the one function that sends a job message.
//!
//! One thread without a listing per teacher, with a seller that nobody owns; the answers go to the operator's inbox. None of the limits of
//! the other chats holds here, so the desk has its own, and each is asked again in the transaction of the message.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::atomic::{AtomicBool, Ordering};

use eno_base::support_thread::get_or_create_listingless_thread;
use eno_base::teachers_alert_copy::{TEACHER_JOBS_BODY, TEACHER_JOBS_TITLE, composite};
use eno_base::teachers_job_dms_constants::{
    JOB_DM_DEFAULT_ON, JOB_DM_ON_VERSIONS, JOB_DM_RULES, JOBS_DESK_NAME, JOBS_DESK_SELLER_ID,
};
use eno_core::cx::{Config, Cx, Error};
use eno_db::sqlx::{self, types::Json};
use eno_db::{Db, DbError, DbErrorKind, DbTime, Tx, Window, cuid};
use eno_messages::messages::{ConvoForSend, SendError, insert_text_message};
use eno_trust::push::{PushDelivery, PushInput, PushText, send_push_to_profile};
use js_compat::text::{to_lower_case, trim};
use uuid::Uuid;

use crate::job_dms_compose::DmKind;
use crate::job_dms_consent::{job_dm_consented, lock_job_dm_teacher};

/// The account that answers the teachers, if no other is set.
const DEFAULT_OPERATOR: &str = "support@eno.forum";
/// Two a day: one for jobs, one for cover lessons.
const RINGS: (&str, i32) = ("teacher-jobs-notify", 2);

const STOP_ACK: &str = "Got it — no more job messages from us. You can switch them back on any time at https://eno.vn/teachers/job-messages";
const PAUSE_ACK: &str = "I’ve paused job messages for now, in case you’d rather not get them. Tap “Keep sending jobs” to get them again, or “Stop job messages” to turn them off. If you do neither, they switch off in 14 days.";

/// Whose inbox the answers land in: an address, or nothing when the setting is blank.
#[must_use]
pub fn jobs_operator_email(cfg: &Config) -> String {
    let set = cfg
        .get("JOBS_DESK_OPERATOR_EMAIL")
        .or_else(|| cfg.get("RENTAL_CHECK_OPERATOR_EMAIL"));
    to_lower_case(trim(set.unwrap_or(DEFAULT_OPERATOR)))
}

/// `None` must stop the run: a message that nobody can answer is worse than none.
///
/// # Errors
/// The database's.
pub async fn resolve_jobs_operator_profile_id(
    db: &Db,
    cfg: &Config,
) -> Result<Option<Uuid>, DbError> {
    let email = jobs_operator_email(cfg);
    if email.is_empty() {
        return Ok(None);
    }
    Ok(
        sqlx::query_scalar(r#"SELECT id FROM "Profile" WHERE email = $1"#)
            .bind(email)
            .fetch_optional(db)
            .await?,
    )
}

/// The desk's row in `Seller`, made on first use and then not asked for again by this process.
///
/// # Errors
/// The database's.
pub async fn ensure_jobs_desk_seller(db: &Db) -> Result<(), DbError> {
    static ENSURED: AtomicBool = AtomicBool::new(false);
    if ENSURED.load(Ordering::Relaxed) {
        return Ok(());
    }
    let own = db.clone();
    db.run_to_end(async move {
        sqlx::query(r#"INSERT INTO "Seller" (id, name) VALUES ($1, $2) ON CONFLICT DO NOTHING"#)
            .bind(JOBS_DESK_SELLER_ID)
            .bind(JOBS_DESK_NAME)
            .execute(own.one_write())
            .await?;
        ENSURED.store(true, Ordering::Relaxed);
        Ok(())
    })
    .await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotSent {
    /// A message of this kind went out today, or one of the jobs was sent before.
    Duplicate,
    /// The teacher may not be written to, or has just written.
    Held,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendOutcome {
    Sent {
        conversation_id: String,
        message_id: String,
    },
    NotSent(NotSent),
}

/// A job for the ledger.
#[derive(Clone, Debug)]
pub struct SentJob {
    /// `post:…` or `listing:…`.
    pub key: String,
    pub score: i32,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct JobDm {
    pub teacher: Uuid,
    pub operator: Uuid,
    pub kind: DmKind,
    /// `YYYY-MM-DD` in Vietnam.
    pub day: String,
    pub text: String,
    /// When the run read the teacher's answers, by the clock of this process: what they wrote since then holds the message.
    pub replies_read_at: DbTime,
    pub jobs: Vec<SentJob>,
}

/// Why a transaction was taken back.
#[derive(Debug)]
pub enum DeskError {
    /// A condition did not hold. In TypeScript the statement divides by zero.
    Held,
    Send(SendError),
}

impl From<DbError> for DeskError {
    fn from(error: DbError) -> Self {
        Self::Send(SendError::Db(error))
    }
}

impl From<SendError> for DeskError {
    fn from(error: SendError) -> Self {
        Self::Send(error)
    }
}

impl From<DeskError> for Error {
    fn from(error: DeskError) -> Self {
        match error {
            DeskError::Send(SendError::Db(error)) => Self::Db(error),
            error => Self::Other(format!("job dms: {error:?}")),
        }
    }
}

/// `None`: a real failure.
#[must_use]
pub fn abort_reason(e: &DeskError) -> Option<NotSent> {
    match e {
        DeskError::Held => Some(NotSent::Held),
        DeskError::Send(SendError::Db(error)) if error.kind() == DbErrorKind::UniqueViolation => {
            Some(NotSent::Duplicate)
        }
        DeskError::Send(_) => None,
    }
}

fn desk_thread(id: &str, teacher: Uuid, operator: Uuid) -> ConvoForSend {
    ConvoForSend {
        id: id.to_owned(),
        buyer_profile_id: teacher,
        seller_profile_id: Some(operator),
        listing_id: None,
        visa_application_id: None,
    }
}

/// ⛔ The conditions, under the teacher's lock. A message taken back counts as written on both sides, but it holds nothing back.
async fn may_send(tx: &mut Tx<'_>, m: &JobDm, thread: &str) -> Result<bool, DbError> {
    Ok(sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "TeacherJobDmConsent" c
                           WHERE c."profileId" = $1 AND c."optIn" AND c."noticeVersion" = ANY($2) AND c."pausedAt" IS NULL)
              AND EXISTS (SELECT 1 FROM "TeacherProfile" tp WHERE tp."profileId" = $1 AND tp.status = 'live')
              AND (SELECT count(*) FROM "Message" m
                    WHERE m."conversationId" = $3 AND m."senderProfileId" = $4
                      AND m."createdAt" > coalesce((SELECT max(t."createdAt") FROM "Message" t
                                                     WHERE t."conversationId" = $3 AND t."senderProfileId" = $1), 'epoch'::timestamp)) < $5
              AND NOT EXISTS (SELECT 1 FROM "Message" r
                               WHERE r."conversationId" = $3 AND r."senderProfileId" = $1 AND r."createdAt" >= $6 AND r."deletedAt" IS NULL)"#,
    )
    .bind(m.teacher)
    .bind(&JOB_DM_ON_VERSIONS[..])
    .bind(thread)
    .bind(m.operator)
    .bind(JOB_DM_RULES.unanswered_max)
    .bind(m.replies_read_at)
    .fetch_one(&mut **tx)
    .await?)
}

/// The keys of both tables refuse a second message of the kind on a day, and a job that was sent before.
async fn note_in_ledger(tx: &mut Tx<'_>, m: &JobDm, thread: &str) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "TeacherJobDmDay" ("profileId", day, kind, "conversationId", "sentAt") VALUES ($1, $2, $3, $4, $5)"#,
    )
    .bind(m.teacher)
    .bind(&m.day)
    .bind(m.kind.as_str())
    .bind(thread)
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?;
    for job in &m.jobs {
        sqlx::query(
            r#"INSERT INTO "TeacherJobDm" (id, "profileId", "jobKey", mode, kind, day, "conversationId", score, reasons, "createdAt")
               VALUES ($1, $2, $3, 'live', $4, $5, $6, $7, $8, $9)"#,
        )
        .bind(cuid())
        .bind(m.teacher)
        .bind(&job.key)
        .bind(m.kind.as_str())
        .bind(&m.day)
        .bind(thread)
        .bind(job.score)
        .bind(Json(&job.reasons))
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// ⛔ Sends one message, or nothing. The conditions, the ledger and the message are one transaction, so a crash or a second run can cost a
/// message but never double one. The bell and the push come after it, as well as they can.
///
/// # Errors
/// A real failure, a lock not given in three seconds included. Nothing was sent then, unless the kind is `CommitUnknown`.
pub async fn send_job_dm(cx: &Cx, m: JobDm) -> Result<SendOutcome, Error> {
    let own = cx.clone();
    cx.db.run_to_end(async move { send(&own, m).await }).await
}

async fn send(cx: &Cx, m: JobDm) -> Result<SendOutcome, Error> {
    let (teacher, operator) = (m.teacher, m.operator);
    // Asked before a thread is opened, so that nobody gets an empty one. What counts is asked again below.
    let consent: Option<(bool, Option<String>, bool)> = sqlx::query_as(
        r#"SELECT "optIn", "noticeVersion", "pausedAt" IS NOT NULL FROM "TeacherJobDmConsent" WHERE "profileId" = $1"#,
    )
    .bind(teacher)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    if !consent.is_some_and(|(on, notice, paused)| job_dm_consented(on, notice.as_deref(), paused))
    {
        return Ok(SendOutcome::NotSent(NotSent::Held));
    }
    ensure_jobs_desk_seller(&cx.db).await?;
    let thread =
        get_or_create_listingless_thread(&cx.db, teacher, JOBS_DESK_SELLER_ID, operator).await?;
    let convo = desk_thread(&thread.id, teacher, operator);
    let sent = cx
        .db
        .transaction(move |tx| {
            Box::pin(async move {
                lock_job_dm_teacher(tx, teacher).await?;
                if !may_send(tx, &m, &convo.id).await? {
                    return Err(DeskError::Held);
                }
                note_in_ledger(tx, &m, &convo.id).await?;
                Ok(insert_text_message(tx, &convo, operator, &m.text).await?)
            })
        })
        .await;
    match sent {
        Ok(message) => {
            if let Err(error) = ring(cx, teacher, &thread.id).await {
                tracing::error!(%error, "[job-dms] ring");
            }
            Ok(SendOutcome::Sent {
                conversation_id: thread.id,
                message_id: message.id,
            })
        }
        Err(error) => {
            if thread.created {
                drop_empty_thread(&cx.db, &thread.id).await;
            }
            abort_reason(&error).map_or_else(
                || Err(error.into()),
                |reason| Ok(SendOutcome::NotSent(reason)),
            )
        }
    }
}

/// A thread opened for a message that was not sent would show as an empty one.
async fn drop_empty_thread(db: &Db, id: &str) {
    let dropped = sqlx::query(
        r#"DELETE FROM "Conversation" c WHERE c.id = $1 AND NOT EXISTS (SELECT 1 FROM "Message" m WHERE m."conversationId" = c.id)"#,
    )
    .bind(id)
    .execute(db.one_write())
    .await
    .map_err(DbError::from);
    if let Err(error) = dropped {
        tracing::error!(%error, thread = id, "[job-dms] empty thread left");
    }
}

fn push_for(thread: &str) -> PushInput {
    let pair = |vi: &str, en: &str| PushText::Pair {
        vi: vi.to_owned(),
        en: en.to_owned(),
    };
    PushInput {
        title: pair(TEACHER_JOBS_TITLE.vi, TEACHER_JOBS_TITLE.en),
        body: Some(pair(TEACHER_JOBS_BODY.vi, TEACHER_JOBS_BODY.en)),
        url: Some(format!("/messages/{thread}")),
        tag: Some(format!("convo-{thread}")),
        badge: None,
        silent: None,
        ring: None,
    }
}

/// The bell keeps both languages, the push gets the teacher's.
async fn ring(cx: &Cx, teacher: Uuid, thread: &str) -> Result<(), DbError> {
    let (name, a_day) = RINGS;
    let who = teacher.to_string();
    let turn = cx.db.rate_limit(name, &who, a_day, Window::days(1));
    if !turn.await.success {
        return Ok(());
    }
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, "conversationId", read, "createdAt")
           VALUES ($1, $2, 'teacher_jobs', $3, $4, $5, false, $6)"#,
    )
    .bind(cuid())
    .bind(teacher)
    .bind(composite(TEACHER_JOBS_TITLE.vi, TEACHER_JOBS_TITLE.en))
    .bind(composite(TEACHER_JOBS_BODY.vi, TEACHER_JOBS_BODY.en))
    .bind(thread)
    .bind(DbTime::now())
    .execute(cx.db.one_write())
    .await?;
    send_push_to_profile(cx, teacher, push_for(thread), &PushDelivery::default()).await?;
    Ok(())
}

/// What an answer of the teacher does to their switch, unless they switched it on themselves after that answer. eno's default is no such
/// switch-on: what they wrote before it still counts.
#[derive(Clone, Copy)]
enum Flip {
    Pause,
    Stop,
}

/// The change and its one line in the chat are one transaction. `false`: there was nothing to change, and nothing is said.
async fn flip(
    db: &Db,
    teacher: Uuid,
    operator: Uuid,
    conversation: &str,
    reply_at: DbTime,
    now: DbTime,
    flip: Flip,
) -> Result<bool, Error> {
    let convo = desk_thread(conversation, teacher, operator);
    let done = db
        .transaction(move |tx| {
            Box::pin(async move {
                lock_job_dm_teacher(tx, teacher).await?;
                let (update, line) = match flip {
                    Flip::Pause => (
                        sqlx::query(
                            r#"UPDATE "TeacherJobDmConsent" SET "pausedAt" = $2, "updatedAt" = $2
                                WHERE "profileId" = $1 AND "optIn" AND "pausedAt" IS NULL AND ("optInAt" <= $3 OR "noticeVersion" = $4)"#,
                        ),
                        PAUSE_ACK,
                    ),
                    // Who never chose gets the OFF row too: that row is what `enrol_default_on` respects.
                    Flip::Stop => (
                        sqlx::query(
                            r#"INSERT INTO "TeacherJobDmConsent" AS k ("profileId", "optIn", "withdrawnAt", "updatedAt") VALUES ($1, false, $2, $2)
                               ON CONFLICT ("profileId") DO UPDATE SET "optIn" = false, "withdrawnAt" = $2, "updatedAt" = $2
                                WHERE (k."optIn" AND (k."optInAt" <= $3 OR k."noticeVersion" = $4)) OR (k."optInAt" IS NULL AND k."withdrawnAt" IS NULL)"#,
                        ),
                        STOP_ACK,
                    ),
                };
                let update = update.bind(teacher).bind(now).bind(reply_at);
                let changed = update.bind(JOB_DM_DEFAULT_ON).execute(&mut **tx).await;
                let changed = changed.map_err(DbError::from)?;
                if changed.rows_affected() == 0 {
                    return Err(DeskError::Held);
                }
                insert_text_message(tx, &convo, operator, line).await?;
                Ok(())
            })
        })
        .await;
    match done {
        Ok(()) => Ok(true),
        Err(DeskError::Held) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// An account in a log line (decision 13): enough to look its row up, not the id.
pub(crate) fn masked(account: Uuid) -> String {
    format!("{:08x}***", account.as_fields().0)
}

/// An answer that may have asked to stop: nothing is sent until the teacher says so. `false`: paused or off already, or switched on since.
///
/// # Errors
/// The next run tries again: neither the pause nor its line was saved.
pub async fn pause_job_dms(
    db: &Db,
    teacher: Uuid,
    operator: Uuid,
    conversation: &str,
    reply_at: DbTime,
    now: DbTime,
) -> Result<bool, Error> {
    let pause = Flip::Pause;
    let paused = flip(db, teacher, operator, conversation, reply_at, now, pause).await?;
    if paused {
        tracing::info!(profile_id = %masked(teacher), "[job-dms] paused");
    }
    Ok(paused)
}

/// "Keep sending jobs". Nothing is said: the teacher's own words are the answer.
///
/// # Errors
/// The database's.
pub async fn resume_job_dms(db: &Db, teacher: Uuid, now: DbTime) -> Result<bool, DbError> {
    let own = db.clone();
    db.run_to_end(async move {
        let lifted = sqlx::query(
            r#"UPDATE "TeacherJobDmConsent" SET "pausedAt" = NULL, "updatedAt" = $2
                WHERE "profileId" = $1 AND "optIn" AND "pausedAt" IS NOT NULL"#,
        )
        .bind(teacher)
        .bind(now)
        .execute(own.one_write())
        .await?;
        Ok(lifted.rows_affected() == 1)
    })
    .await
}

/// ⛔ The teacher's STOP. Its line is the one message that goes out without the consent. `false`: it was off already, or
/// they switched it on themselves since.
///
/// # Errors
/// The next run tries again: neither the withdrawal nor its line was saved.
pub async fn honour_stop(
    db: &Db,
    teacher: Uuid,
    operator: Uuid,
    conversation: &str,
    reply_at: DbTime,
    now: DbTime,
) -> Result<bool, Error> {
    let stop = Flip::Stop;
    let stopped = flip(db, teacher, operator, conversation, reply_at, now, stop).await?;
    if stopped {
        tracing::info!(profile_id = %masked(teacher), why = "stop_reply", "[job-dms] withdrawn");
    }
    Ok(stopped)
}

#[cfg(test)]
#[path = "job_dms_desk_tests.rs"]
pub(crate) mod tests;
