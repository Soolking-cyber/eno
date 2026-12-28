//! `src/lib/teachers/read-unanswered.ts`; unit `area:cron-reply-reminders#1`, note `area-cron-reply-reminders-1.md`.
//!
//! "Did you mean to reply?": one email to a teacher who opened a message and wrote nothing back, two days after it. The unread emails of
//! [`crate::message_emails`] stop as soon as a thread is opened.
//!
//! ⛔ Once about a message, and not again in the thread before an unread email has moved its row on. It is recorded in the row of the unread
//! emails as `read@<time of the message>`, which `parse_kind` reads as no stage with that anchor: a newer message starts an ordinary episode.
//!
//! ⛔ Never after the third unread email about the same message, which said it was the last. ⛔ Any sign of an answer counts as one: the
//! teacher ever wrote in the chat, reacted to the newest message, or deleted the chat. ⛔ Never about a suspended sender, and not while the
//! teacher is on the site.
//!
//! Where it differs from TypeScript: threads and messages of one moment are ordered by `id` (decision 5).

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use eno_base::teachers_constants::TEACHER_LISTING_TYPE;
use eno_core::cx::Cx;
use eno_db::{DbError, DbTime, Tx, TxOptions, sqlx};
use eno_trust::user_blocks::blocked_conversation_ids;
use indexmap::IndexMap;
use uuid::Uuid;

use crate::message_emails::{
    ClaimError, EmailState, MAX_AGE_MS, MAX_THREADS_PER_EMAIL, Stage, THREAD_GAP_MS, ThreadLedger,
    Times, claim_state, may_email, parse_kind, quiet_soon,
};

const HOUR: i64 = 60 * 60 * 1000;
const AFTER_MS: i64 = 48 * HOUR;
/// Seen more recently, the teacher may be writing the answer now.
const NOT_SEEN_FOR_MS: i64 = 3 * HOUR;
/// Threads read in one run, the newest first.
const MAX_THREADS: i64 = 5000;
const CLAIM_LIMIT: Duration = Duration::from_secs(20);
const READ: &str = "read@";

fn read_kind(at: DbTime) -> String {
    format!("{READ}{at}")
}

/// A thread that its teacher read and left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadThread {
    pub conversation_id: String,
    /// The teacher.
    pub person: Uuid,
    /// Of the newest message.
    pub message_at: DbTime,
    /// The last email about the thread.
    pub row: Option<ThreadLedger>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueRead {
    pub conversation_id: String,
    pub message_at: DbTime,
    /// The row the plan read.
    pub prev: Option<ThreadLedger>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedReadEmail {
    pub person: Uuid,
    pub due: Vec<DueRead>,
    pub had_state: bool,
    pub prev_last_email_at: Option<DbTime>,
}

/// `$1` no older than this, `$2` the listing type of teachers, `$3` not seen since, `$4` the most, `$5` and `$6` only these threads of this
/// teacher. ⛔ The limit cuts the threads before it is asked who wrote in them, as in TypeScript.
const FOUND: &str = r#"
    SELECT f.id, f.person, m."createdAt", e."emailedAt", e.kind
      FROM (SELECT c.id, c."sellerProfileId" AS person, c."buyerProfileId" AS buyer, c."lastMessageAt"
              FROM public."Conversation" c
              JOIN public."Listing" l ON l.id = c."listingId"
              JOIN public."Profile" teacher ON teacher.id = c."sellerProfileId"
              JOIN public."Profile" buyer ON buyer.id = c."buyerProfileId"
             WHERE c."sellerUnread" = 0 AND c."lastMessageAt" >= $1
               AND l."listingType" = $2
               AND EXISTS (SELECT 1 FROM public."TeacherProfile" t WHERE t."profileId" = teacher.id AND t.status = 'live')
               AND (teacher."lastSeenAt" IS NULL OR teacher."lastSeenAt" < $3)
               AND (c."sellerDeletedAt" IS NULL OR c."lastMessageAt" > c."sellerDeletedAt")
               AND buyer."enforcementState" <> 'suspended'
               AND ($5::text[] IS NULL OR c.id = ANY($5))
               AND ($6::uuid IS NULL OR c."sellerProfileId" = $6)
             ORDER BY c."lastMessageAt" DESC, c.id DESC
             LIMIT $4) f
      JOIN LATERAL (
           SELECT id, "senderProfileId", "createdAt" FROM public."Message"
            WHERE "conversationId" = f.id AND "deletedAt" IS NULL
            ORDER BY "createdAt" DESC, id DESC LIMIT 1) m ON true
      LEFT JOIN public."TeacherMessageEmailThread" e ON e."conversationId" = f.id
     WHERE f.person <> f.buyer AND m."senderProfileId" = f.buyer
       AND NOT EXISTS (SELECT 1 FROM public."Message" w WHERE w."conversationId" = f.id AND w."senderProfileId" = f.person)
       AND NOT EXISTS (SELECT 1 FROM public."MessageReaction" r WHERE r."messageId" = m.id AND r."profileId" = f.person)
     ORDER BY f."lastMessageAt" DESC, f.id DESC"#;

type FoundRow = (String, Uuid, DbTime, Option<DbTime>, Option<String>);

/// The threads of [`FOUND`] that wait at `now`. `only`: these of this teacher.
async fn found(
    db: impl sqlx::PgExecutor<'_>,
    now: i64,
    only: Option<(&[String], Uuid)>,
) -> Result<Vec<ReadThread>, DbError> {
    let moments = (
        DbTime::from_millis(now - MAX_AGE_MS),
        DbTime::from_millis(now - NOT_SEEN_FOR_MS),
    );
    let (Some(since), Some(seen)) = moments else {
        return Ok(Vec::new());
    };
    let rows: Vec<FoundRow> = sqlx::query_as(FOUND)
        .bind(since)
        .bind(TEACHER_LISTING_TYPE)
        .bind(seen)
        .bind(MAX_THREADS)
        .bind(only.map(|(ids, _)| ids))
        .bind(only.map(|(_, person)| person))
        .fetch_all(db)
        .await?;
    let thread = |(conversation_id, person, message_at, emailed_at, kind): FoundRow| ReadThread {
        conversation_id,
        person,
        message_at,
        row: emailed_at
            .zip(kind)
            .map(|(emailed_at, kind)| ThreadLedger { emailed_at, kind }),
    };
    Ok(rows.into_iter().map(thread).collect())
}

/// Every thread that its teacher read and left, the newest first, with the row about it.
///
/// # Errors
/// When a query fails.
pub async fn load_read_threads(ctx: &Cx, now: i64) -> Result<Vec<ReadThread>, DbError> {
    let mut threads = found(&ctx.db, now, None).await?;
    // The inbox hides a thread with a blocked person, whoever blocked whom.
    let mut hidden: HashMap<Uuid, HashSet<String>> = HashMap::new();
    for thread in &threads {
        if let Entry::Vacant(place) = hidden.entry(thread.person) {
            let blocked = blocked_conversation_ids(ctx, thread.person).await?;
            place.insert(blocked.into_iter().collect());
        }
    }
    threads.retain(|thread| {
        !hidden
            .get(&thread.person)
            .is_some_and(|h| h.contains(&thread.conversation_id))
    });
    Ok(threads)
}

fn is_due(thread: &ReadThread, now: i64) -> bool {
    if !(AFTER_MS..=MAX_AGE_MS).contains(&(now - thread.message_at.millis())) {
        return false;
    }
    let Some(row) = &thread.row else { return true };
    if row.kind.starts_with(READ) || now - row.emailed_at.millis() < THREAD_GAP_MS {
        return false;
    }
    let was_the_last = parse_kind(&row.kind).0 == Some(Stage::Third);
    !(was_the_last && row.emailed_at >= thread.message_at)
}

/// One email for each teacher, about every thread that is due, in the order the threads were read.
#[must_use]
pub fn plan_read_emails(
    threads: &[ReadThread],
    states: &HashMap<Uuid, EmailState>,
    times: &Times,
    now: i64,
) -> Vec<PlannedReadEmail> {
    if quiet_soon(now) {
        return Vec::new();
    }
    let mut people: IndexMap<Uuid, Vec<&ReadThread>> = IndexMap::new();
    for thread in threads.iter().filter(|thread| is_due(thread, now)) {
        people.entry(thread.person).or_default().push(thread);
    }
    let email = |(person, threads): (Uuid, Vec<&ReadThread>)| {
        let state = states.get(&person);
        let due = |thread: &ReadThread| DueRead {
            conversation_id: thread.conversation_id.clone(),
            message_at: thread.message_at,
            prev: thread.row.clone(),
        };
        may_email(state, times.get(&person), now).then(|| PlannedReadEmail {
            person,
            due: threads
                .into_iter()
                .take(MAX_THREADS_PER_EMAIL)
                .map(due)
                .collect(),
            had_state: state.is_some(),
            prev_last_email_at: state.and_then(|state| state.last_email_at),
        })
    };
    people.into_iter().filter_map(email).collect()
}

async fn record(
    tx: &mut Tx<'_>,
    person: Uuid,
    thread: &DueRead,
    at: DbTime,
) -> Result<(), ClaimError> {
    let kind = read_kind(thread.message_at);
    let Some(prev) = &thread.prev else {
        // ⛔ No ON CONFLICT: a row that is there now means that somebody else was first.
        sqlx::query(
            r#"INSERT INTO public."TeacherMessageEmailThread" ("conversationId", "profileId", "emailedAt", kind) VALUES ($1, $2, $3, $4)"#,
        )
        .bind(&thread.conversation_id)
        .bind(person)
        .bind(at)
        .bind(kind)
        .execute(&mut **tx)
        .await?;
        return Ok(());
    };
    let moved = sqlx::query(
        r#"UPDATE public."TeacherMessageEmailThread" SET "emailedAt" = $4, kind = $5
            WHERE "conversationId" = $1 AND "emailedAt" = $2 AND kind = $3"#,
    )
    .bind(&thread.conversation_id)
    .bind(prev.emailed_at)
    .bind(&prev.kind)
    .bind(at)
    .bind(kind)
    .execute(&mut **tx)
    .await?;
    if moved.rows_affected() == 1 {
        Ok(())
    } else {
        Err(ClaimError::Lost)
    }
}

/// Records one email before it is sent, in one transaction: wins the teacher's row, reads the threads again, and records those that still
/// end in the same message. `None`: nothing was recorded, and the teacher is left out of this run.
/// [`crate::message_emails::release_message_email`] undoes it.
///
/// # Errors
/// When the database fails for another reason than that somebody else was first.
pub async fn claim_read_email(
    ctx: &Cx,
    email: &PlannedReadEmail,
    at: DbTime,
) -> Result<Option<Vec<DueRead>>, DbError> {
    if quiet_soon(at.millis()) {
        return Ok(None);
    }
    // ⛔ Before the transaction, which must not wait for a second connection.
    let blocked = blocked_conversation_ids(ctx, email.person).await?;
    let blocked: HashSet<String> = blocked.into_iter().collect();
    let email = email.clone();
    let claimed = ctx
        .db
        .transaction_with(TxOptions::limit(CLAIM_LIMIT), move |tx| {
            Box::pin(async move {
                let prev = email.prev_last_email_at;
                claim_state(tx, email.person, email.had_state, prev, at).await?;
                let ids: Vec<String> = email
                    .due
                    .iter()
                    .map(|d| d.conversation_id.clone())
                    .collect();
                let still = found(&mut **tx, at.millis(), Some((&ids, email.person))).await?;
                let still: HashMap<&str, DbTime> = still
                    .iter()
                    .filter(|thread| !blocked.contains(&thread.conversation_id))
                    .map(|thread| (thread.conversation_id.as_str(), thread.message_at))
                    .collect();
                let mut applied = email.due;
                applied.retain(|d| still.get(d.conversation_id.as_str()) == Some(&d.message_at));
                if applied.is_empty() {
                    return Err(ClaimError::Lost);
                }
                for thread in &applied {
                    record(tx, email.person, thread, at).await?;
                }
                Ok(applied)
            })
        })
        .await;
    match claimed {
        Ok(applied) => Ok(Some(applied)),
        Err(ClaimError::Lost) => Ok(None),
        Err(ClaimError::Db(error)) => Err(error),
    }
}

#[cfg(test)]
#[path = "read_unanswered_tests.rs"]
pub(crate) mod tests;
