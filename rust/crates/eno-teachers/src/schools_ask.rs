//! `src/lib/teachers/schools-ask.ts`; unit `shared:lib/teachers#10`, note `shared-lib_teachers-10.md`.
//!
//! "Which schools have you taught at?": one chat message and one mail per teacher, ever.
//!
//! ⛔ The row of `TeacherSchoolsAsk` is written in the transaction of the chat message, so nobody is asked twice; its `emailedAt` is the claim
//! for the mail. The two times of that table are `timestamptz`, unlike all others here: [`DbTime`] is not for them.

#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use eno_base::digest_schedule::{ict_day, ict_day_label};
use eno_base::log::{ErrorInfo, log_error};
use eno_base::support_thread::get_or_create_listingless_thread;
use eno_base::teachers_constants::HOME_HIDDEN_TEACHER_LISTING_IDS;
use eno_base::teachers_job_dms_constants::{JOB_DM_ON_VERSIONS, JOBS_DESK_SELLER_ID};
use eno_base::unsubscribe_token::UnsubscribeKey;
use eno_core::cx::{Cx, Error};
use eno_db::{DbError, DbErrorKind, DbTime, Tx, Window, sqlx};
use eno_messages::messages::{ConvoForSend, SendError, insert_text_message};
use eno_send::emails_layout::EmailLang;
use eno_send::mail::{MailMessage, OnceOutcome, mail_enabled, send_mail_once};
use eno_trust::push::{PushDelivery, PushInput, PushText, send_push_to_profile};
use js_compat::text::{is_space, to_lower_case, utf16_len};
use js_compat::url::encode_component;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::emails_schools_ask::{
    SchoolsAskCopy, render_schools_ask, schools_ask_chat_text, schools_ask_copy,
};
use crate::job_dms_consent::lock_job_dm_teacher;
use crate::job_dms_desk::ensure_jobs_desk_seller;

/// Chat messages a run.
pub const SCHOOLS_ASK_PER_RUN: usize = 50;
/// Mails a day, over all runs: the provider's day is shared with every other mail.
pub const SCHOOLS_ASK_EMAILS_PER_DAY: i64 = 50;
/// Minutes of the day in Vietnam, the last one not in it: before the digest goes out.
const EMAIL_WINDOW: std::ops::Range<i64> = 480..520;
/// The bell of the job messages, so that both together ring twice a day at most.
const PUSH_LIMIT: (&str, i32) = ("teacher-jobs-notify", 2);
const PUSH_TITLE: &str = "Alex · eno.vn";

const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 86_400_000;

/// A teacher to ask, or to mail.
#[derive(Clone, PartialEq, Eq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct Candidate {
    pub profile_id: Uuid,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub locale: Option<String>,
    /// There is an address, and the teacher takes mail from eno.
    pub email_ok: bool,
}

/// It names a person: that may not reach a log.
impl fmt::Debug for Candidate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Candidate")
            .field("profile_id", &self.profile_id)
            .finish_non_exhaustive()
    }
}

/// What the message says about the directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchoolStats {
    pub schools: i64,
    pub reviewed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskOutcome {
    Sent,
    /// Asked before, switched off, hidden, or the teacher has written since and waits for an answer.
    Held,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmailOutcome {
    Sent,
    Skipped,
    /// Certainly not sent.
    Refused,
    /// ⛔ It may have been sent, so it is not sent again.
    Unknown,
    /// Refused, and every other mail of this run would be.
    Stop,
}

/// `inEmailWindow`: 08:00 to 08:40 in Vietnam.
#[must_use]
pub fn in_email_window(now: DbTime) -> bool {
    let minute = (now.millis() + 7 * HOUR_MS).rem_euclid(DAY_MS) / 60_000;
    EMAIL_WINDOW.contains(&minute)
}

fn lang_of(locale: Option<&str>) -> EmailLang {
    if to_lower_case(locale.unwrap_or_default()).starts_with("vi") {
        EmailLang::Vi
    } else {
        EmailLang::En
    }
}

/// The name to greet with: the last word of a Vietnamese name, the first of any other. `None` when it looks like no name.
fn first_name_of(display_name: Option<&str>, lang: EmailLang) -> Option<&str> {
    let mut words = display_name
        .unwrap_or_default()
        .split(is_space)
        .filter(|word| !word.is_empty());
    let name = match lang {
        EmailLang::Vi => words.next_back(),
        EmailLang::En => words.next(),
    };
    name.filter(|name| utf16_len(name) <= 40 && !name.contains(['@', '<', '>']))
}

fn copy_for(t: &Candidate, stats: SchoolStats, origin: &str) -> SchoolsAskCopy {
    let lang = lang_of(t.locale.as_deref());
    let name = first_name_of(t.display_name.as_deref(), lang);
    schools_ask_copy(lang, name, stats.schools, stats.reviewed, origin)
}

/// Whether the table is there: `scripts/teacher-schools-ask.sql` makes it, not Prisma.
///
/// # Errors
/// The database's.
pub async fn schools_ask_ready(cx: &Cx) -> Result<bool, Error> {
    let there =
        sqlx::query_scalar(r#"SELECT to_regclass('public."TeacherSchoolsAsk"') IS NOT NULL"#)
            .fetch_one(&cx.db)
            .await
            .map_err(DbError::from)?;
    Ok(there)
}

/// The mails claimed since midnight in Vietnam; the daily digest leaves room for them.
///
/// # Errors
/// The database's.
pub async fn schools_ask_emails_today(cx: &Cx, now: DbTime) -> Result<i64, Error> {
    if !schools_ask_ready(cx).await? {
        return Ok(0);
    }
    let midnight = DbTime::from_millis(ict_day(now.millis()) * DAY_MS - 7 * HOUR_MS);
    let count =
        sqlx::query_scalar(r#"SELECT count(*) FROM "TeacherSchoolsAsk" WHERE "emailedAt" >= $1"#)
            .bind(midnight.map(DbTime::as_utc))
            .fetch_one(&cx.db)
            .await
            .map_err(DbError::from)?;
    Ok(count)
}

/// Whom to ask, the oldest profile first: on the site, agreed to job messages, never asked, no job message today, and nothing written to the
/// desk that waits for an answer.
///
/// # Errors
/// The database's.
pub async fn schools_ask_candidates(
    cx: &Cx,
    now: DbTime,
    excluded_emails: &[String],
) -> Result<Vec<Candidate>, Error> {
    let mut found: Vec<Candidate> = sqlx::query_as(
        r#"SELECT tp."profileId", p.email, p."displayName", p.locale, coalesce(p.email, '') <> '' AND p."weeklyDigestOptIn" AS "emailOk"
             FROM "TeacherProfile" tp
             JOIN "Listing" l ON l.id = tp."listingId" AND l.status = 'active' AND l.verified
             JOIN "Profile" p ON p.id = tp."profileId"
             JOIN "TeacherJobDmConsent" k ON k."profileId" = tp."profileId" AND k."optIn" AND k."noticeVersion" = ANY($1) AND k."pausedAt" IS NULL
            WHERE tp.status = 'live' AND l.id <> ALL($2)
              AND NOT EXISTS (SELECT 1 FROM "TeacherSchoolsAsk" a WHERE a."profileId" = tp."profileId")
              AND NOT EXISTS (SELECT 1 FROM "TeacherJobDmDay" d WHERE d."profileId" = tp."profileId" AND d.day = $3)
              AND NOT EXISTS (
                SELECT 1 FROM "Conversation" c WHERE c."buyerProfileId" = tp."profileId" AND c."sellerId" = $4 AND c."listingId" IS NULL
                   AND (SELECT m."senderProfileId" FROM "Message" m WHERE m."conversationId" = c.id AND m."deletedAt" IS NULL
                         ORDER BY m."createdAt" DESC, m.id DESC LIMIT 1) = c."buyerProfileId")
            ORDER BY tp."createdAt", tp.id"#,
    )
    .bind(JOB_DM_ON_VERSIONS)
    .bind(HOME_HIDDEN_TEACHER_LISTING_IDS)
    .bind(ict_day_label(ict_day(now.millis())))
    .bind(JOBS_DESK_SELLER_ID)
    .fetch_all(&cx.db)
    .await
    .map_err(DbError::from)?;
    let excluded = lowered(excluded_emails);
    found.retain(|t| !excluded.contains(&to_lower_case(t.email.as_deref().unwrap_or_default())));
    Ok(found)
}

fn lowered(emails: &[String]) -> Vec<String> {
    emails.iter().map(|email| to_lower_case(email)).collect()
}

/// Asked in the chat and not mailed yet, the longest waiting first.
///
/// # Errors
/// The database's.
pub async fn schools_ask_emails_owed(
    cx: &Cx,
    excluded_emails: &[String],
) -> Result<Vec<Candidate>, Error> {
    let owed = sqlx::query_as(
        r#"SELECT a."profileId", p.email, p."displayName", p.locale, p.email <> '' AS "emailOk"
             FROM "TeacherSchoolsAsk" a
             JOIN "Profile" p ON p.id = a."profileId"
             JOIN "TeacherProfile" tp ON tp."profileId" = a."profileId" AND tp.status = 'live'
             JOIN "TeacherJobDmConsent" k ON k."profileId" = a."profileId" AND k."optIn" AND k."pausedAt" IS NULL AND k."noticeVersion" = ANY($1)
            WHERE a."emailedAt" IS NULL AND p."weeklyDigestOptIn" AND p.email IS NOT NULL AND lower(p.email) <> ALL($2)
              AND coalesce((SELECT m."senderProfileId" FROM "Message" m WHERE m."conversationId" = a."conversationId" AND m."deletedAt" IS NULL
                             ORDER BY m."createdAt" DESC, m.id DESC LIMIT 1) <> a."profileId", true)
            ORDER BY a."sentAt", a."profileId""#,
    )
    .bind(JOB_DM_ON_VERSIONS)
    .bind(lowered(excluded_emails))
    .fetch_all(&cx.db)
    .await
    .map_err(DbError::from)?;
    Ok(owed)
}

/// # Errors
/// The database's.
pub async fn school_stats(cx: &Cx) -> Result<SchoolStats, Error> {
    let (schools, reviewed) = sqlx::query_as(
        r#"SELECT (SELECT count(*) FROM "School" WHERE status = 'active'),
                  EXISTS (SELECT 1 FROM "SchoolReview" WHERE status = 'published')"#,
    )
    .fetch_one(&cx.db)
    .await
    .map_err(DbError::from)?;
    Ok(SchoolStats { schools, reviewed })
}

/// Why nothing was written.
enum Undone {
    Held,
    Failed(SendError),
}

impl From<DbError> for Undone {
    fn from(error: DbError) -> Self {
        Self::from(SendError::Db(error))
    }
}

impl From<SendError> for Undone {
    /// The ledger's key: another run has asked this teacher.
    fn from(error: SendError) -> Self {
        match error {
            SendError::Db(error) if error.kind() == DbErrorKind::UniqueViolation => Self::Held,
            error => Self::Failed(error),
        }
    }
}

/// Everything the choice of the candidates looked at, once more under the teacher's lock: they may have written, or switched it off, since.
async fn note_the_ask(tx: &mut Tx<'_>, teacher: Uuid, thread: &str) -> Result<(), Undone> {
    lock_job_dm_teacher(tx, teacher).await?;
    let may: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "TeacherJobDmConsent" k
                           WHERE k."profileId" = $1 AND k."optIn" AND k."noticeVersion" = ANY($2) AND k."pausedAt" IS NULL)
              AND EXISTS (SELECT 1 FROM "TeacherProfile" tp WHERE tp."profileId" = $1 AND tp.status = 'live')
              AND NOT EXISTS (SELECT 1 FROM "TeacherSchoolsAsk" a WHERE a."profileId" = $1)
              AND coalesce((SELECT m."senderProfileId" FROM "Message" m WHERE m."conversationId" = $3 AND m."deletedAt" IS NULL
                             ORDER BY m."createdAt" DESC, m.id DESC LIMIT 1) <> $1, true)"#,
    )
    .bind(teacher)
    .bind(JOB_DM_ON_VERSIONS)
    .bind(thread)
    .fetch_one(&mut **tx)
    .await
    .map_err(DbError::from)?;
    if !may {
        return Err(Undone::Held);
    }
    sqlx::query(
        r#"INSERT INTO "TeacherSchoolsAsk" ("profileId", "conversationId") VALUES ($1, $2)"#,
    )
    .bind(teacher)
    .bind(thread)
    .execute(&mut **tx)
    .await
    .map_err(DbError::from)?;
    Ok(())
}

/// Asks one teacher in their thread with the jobs desk. `operator_id`: the account that answers for the desk.
///
/// # Errors
/// A real failure, a lock not given in three seconds included. Nothing was sent then.
pub async fn send_schools_ask_message(
    cx: &Cx,
    t: &Candidate,
    operator_id: Uuid,
    stats: SchoolStats,
    origin: &str,
) -> Result<AskOutcome, Error> {
    let teacher = t.profile_id;
    ensure_jobs_desk_seller(&cx.db).await?;
    let thread =
        get_or_create_listingless_thread(&cx.db, teacher, JOBS_DESK_SELLER_ID, operator_id).await?;
    let copy = copy_for(t, stats, origin);
    let convo = ConvoForSend {
        id: thread.id.clone(),
        buyer_profile_id: teacher,
        seller_profile_id: Some(operator_id),
        listing_id: None,
        visa_application_id: None,
    };
    let text = schools_ask_chat_text(&copy);
    let sent = cx
        .db
        .transaction(move |tx| {
            Box::pin(async move {
                note_the_ask(tx, teacher, &convo.id).await?;
                insert_text_message(tx, &convo, operator_id, &text).await?;
                Ok::<_, Undone>(())
            })
        })
        .await;
    if let Err(undone) = sent {
        if thread.created {
            drop_empty_thread(cx, &thread.id).await;
        }
        return match undone {
            Undone::Held => Ok(AskOutcome::Held),
            Undone::Failed(SendError::Db(error)) => Err(error.into()),
            Undone::Failed(error) => Err(Error::Other(format!("schools ask: {error:?}"))),
        };
    }
    ring(cx, teacher, &thread.id, copy.subject).await;
    Ok(AskOutcome::Sent)
}

/// A thread opened for a message that was not sent would show as an empty one.
async fn drop_empty_thread(cx: &Cx, id: &str) {
    let dropped = sqlx::query(
        r#"DELETE FROM "Conversation" c WHERE c.id = $1 AND NOT EXISTS (SELECT 1 FROM "Message" m WHERE m."conversationId" = c.id)"#,
    )
    .bind(id)
    .execute(cx.db.one_write())
    .await
    .map_err(DbError::from);
    if let Err(error) = dropped {
        let error = ErrorInfo {
            name: Some("DbError".to_owned()),
            message: error.to_string(),
            stack: None,
        };
        let op = Value::from("schools-ask.empty-thread");
        log_error(error, Map::from_iter([("op".to_owned(), op)]));
    }
}

/// Best effort, after the commit.
async fn ring(cx: &Cx, teacher: Uuid, thread: &str, subject: &str) {
    let (name, a_day) = PUSH_LIMIT;
    let who = teacher.to_string();
    let turn = cx.db.rate_limit(name, &who, a_day, Window::days(1));
    if !turn.await.success {
        return;
    }
    let push = PushInput {
        title: PushText::Plain(PUSH_TITLE.to_owned()),
        body: Some(PushText::Plain(subject.to_owned())),
        url: Some(format!("/messages/{thread}")),
        tag: Some(format!("convo-{thread}")),
        badge: None,
        silent: None,
        ring: None,
    };
    if let Err(error) = send_push_to_profile(cx, teacher, push, &PushDelivery::default()).await {
        tracing::error!(%error, "[schools-ask] push");
    }
}

/// Mails one teacher who was asked in the chat. The claim comes first; it is given back only after a refusal that a later day can mend.
///
/// # Errors
/// The database's.
pub async fn email_schools_ask(
    cx: &Cx,
    t: &Candidate,
    stats: SchoolStats,
    origin: &str,
) -> Result<EmailOutcome, Error> {
    let Some(address) = t
        .email
        .as_deref()
        .filter(|address| t.email_ok && !address.is_empty() && mail_enabled(cx))
    else {
        return Ok(EmailOutcome::Skipped);
    };
    let key = UnsubscribeKey::from_env(|name| cx.config.get(name));
    let Some(token) = key.and_then(|key| key.mint(&t.profile_id.to_string())) else {
        return Ok(EmailOutcome::Skipped);
    };
    let claimed = sqlx::query(
        r#"UPDATE "TeacherSchoolsAsk" SET "emailedAt" = now() WHERE "profileId" = $1 AND "emailedAt" IS NULL"#,
    )
    .bind(t.profile_id)
    .execute(cx.db.one_write())
    .await
    .map_err(DbError::from)?;
    if claimed.rows_affected() != 1 {
        return Ok(EmailOutcome::Skipped);
    }
    let token = encode_component(&token);
    let mail = render_schools_ask(
        &copy_for(t, stats, origin),
        origin,
        &format!("{origin}/unsubscribe?token={token}"),
    );
    let header = |name: &str, value: String| (name.to_owned(), value);
    let message = MailMessage {
        to: address.to_owned(),
        subject: mail.subject,
        html: mail.html,
        text: Some(mail.text),
        headers: vec![
            header(
                "List-Unsubscribe",
                format!("<{origin}/api/unsubscribe?token={token}>"),
            ),
            header(
                "List-Unsubscribe-Post",
                "List-Unsubscribe=One-Click".to_owned(),
            ),
        ],
        attachments: Vec::new(),
        from_name: None,
    };
    // The day is in the key: a retry of the same morning is the same request, and one after a refusal is a new one on another day.
    let day = ict_day_label(ict_day(DbTime::now().millis()));
    let key = format!("schools-ask:{}:{day}", t.profile_id);
    let answer = send_mail_once(cx, &message, &key, false).await;
    match answer.outcome {
        OnceOutcome::Sent => Ok(EmailOutcome::Sent),
        OnceOutcome::Unknown => Ok(EmailOutcome::Unknown),
        OnceOutcome::Refused => {
            // A refusal of this very message keeps the claim: tried once, not every morning.
            let later = matches!(
                answer.name.as_deref(),
                Some("rate_limit_exceeded" | "daily_quota_exceeded" | "monthly_quota_exceeded")
            );
            if later {
                sqlx::query(
                    r#"UPDATE "TeacherSchoolsAsk" SET "emailedAt" = NULL WHERE "profileId" = $1"#,
                )
                .bind(t.profile_id)
                .execute(cx.db.one_write())
                .await
                .map_err(DbError::from)?;
            }
            Ok(if answer.stop_run {
                EmailOutcome::Stop
            } else {
                EmailOutcome::Refused
            })
        }
    }
}

#[cfg(test)]
#[path = "schools_ask_tests.rs"]
mod tests;
