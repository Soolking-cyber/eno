//! `src/lib/teachers/zalo-invite.ts`; unit `area:cron-cover-zalo-invite#1`, note `area-cron-cover-zalo-invite-1.md`.
//!
//! The one-time "Zalo for urgent cover" invite: each cover teacher without a Zalo number is told once, in the jobs-desk chat where
//! that is allowed, otherwise by a bell in the app. A paused teacher, and one whose reply was not read yet, is left for a later run.
//!
//! ⛔ Never twice: `coverZaloInvitedAt` is claimed in the transaction of the message or the bell, under the teacher's job-message lock
//! and then the teacher lock that switching cover off takes.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::time::Duration;

use eno_base::teachers_constants::HOME_HIDDEN_TEACHER_LISTING_IDS;
use eno_base::teachers_cover::COVER_CONSENT_VERSION;
use eno_base::teachers_job_dms_constants::{
    JOB_DM_ON_VERSIONS, JOB_DMS_MODE_KEY, JOBS_DESK_SELLER_ID, JobDmsMode,
};
use eno_core::cx::{Cx, Error};
use eno_db::sqlx::{self, PgConnection, Postgres, Row};
use eno_db::{Db, DbError, DbTime, Isolation, LockKey, Tx, TxOptions, cuid};
use eno_messages::messages::{ConvoForSend, SendError, SendOpts, insert_message_with};
use serde::Serialize;
use uuid::Uuid;

use crate::job_dms_consent::{job_dm_consented, lock_job_dm_teacher};
use crate::job_dms_desk::{ensure_jobs_desk_seller, masked, resolve_jobs_operator_profile_id};
use crate::job_dms_gates::vn_today;
use crate::job_dms_run::{is_quiet, process_stops, read_mode, take_job_dms_run_lock};
use crate::zalo_invite_copy::{WORDS, Words, ZALO_INVITE_TYPE, compose_cover_zalo_invite};

pub const MAX_PER_RUN: u32 = 200;

pub const PAGE: i64 = 100;

/// `JOB_DM_TX_OPTS`, of the bell.
const BELL_TX: TxOptions = TxOptions {
    isolation: Isolation::ReadCommitted,
    limit: Duration::from_secs(10),
    wait: Duration::from_secs(5),
    idle: None,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobDmConsent {
    pub opt_in: bool,
    pub notice_version: Option<String>,
    pub paused_at: Option<DbTime>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub teacher_profile_id: String,
    pub profile_id: Uuid,
    /// The full name; `None` when it is empty.
    pub first_name: Option<String>,
    pub consent: Option<JobDmConsent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stopped {
    Quiet,
    Busy,
    NoOperator,
    LockError,
    StopsFailed,
}

/// The fields stand in the order in which TypeScript's object gets them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteRun {
    pub dry_run: bool,
    pub eligible: i64,
    pub chat: i64,
    pub bell: i64,
    pub paused: i64,
    pub held: i64,
    pub failed: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<Stopped>,
    /// Still to be told after the run, the paused and the held among them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvitePlan {
    Chat,
    Bell,
    Paused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendResult {
    Chat,
    Bell,
    Paused,
    Held,
    Gone,
}

/// Which way a teacher is told; the send looks again under its locks.
#[must_use]
pub fn plan_of(
    consent: Option<&JobDmConsent>,
    live: bool,
    unanswered: i32,
    sent_today: bool,
) -> InvitePlan {
    let Some(consent) = consent else {
        return InvitePlan::Bell;
    };
    let paused = consent.paused_at.is_some();
    if consent.opt_in && paused {
        InvitePlan::Paused
    } else if job_dm_consented(consent.opt_in, consent.notice_version.as_deref(), paused)
        && live
        && unanswered == 0
        && !sent_today
    {
        InvitePlan::Chat
    } else {
        InvitePlan::Bell
    }
}

/// `inviteWhere`: $1 the demo listings, $2 the cover notice of today.
macro_rules! invitable {
    () => {
        r#""TeacherProfile" tp JOIN "Listing" l ON l.id = tp."listingId"
            WHERE tp.status = 'live' AND l.status = 'active' AND l.verified AND NOT (tp."listingId" = ANY($1))
              AND tp."coverOpen" AND tp."coverConsentVersion" = $2
              AND NOT EXISTS (SELECT 1 FROM "TeacherPrivate" p
                               WHERE p."teacherProfileId" = tp.id AND (p."coverZalo" IS NOT NULL
                                  OR p."coverZaloWithdrawnAt" IS NOT NULL OR p."coverZaloInvitedAt" IS NOT NULL))"#
    };
}

async fn count_invitable(db: &Db) -> Result<i64, DbError> {
    Ok(
        sqlx::query_scalar(concat!("SELECT count(*) FROM ", invitable!()))
            .bind(&HOME_HIDDEN_TEACHER_LISTING_IDS[..])
            .bind(COVER_CONSENT_VERSION)
            .fetch_one(db)
            .await?,
    )
}

/// The next `take` teachers to tell, the oldest profile first, without those this run already looked at.
///
/// # Errors
/// The database's.
pub async fn load_candidates(
    db: &Db,
    take: i64,
    seen: &[String],
) -> Result<Vec<Candidate>, DbError> {
    let rows = sqlx::query(concat!(
        r#"SELECT tp.id, tp."profileId", tp."fullName", k."optIn", k."noticeVersion", k."pausedAt" FROM (SELECT tp.id, tp."profileId", tp."fullName", tp."createdAt" FROM "#,
        invitable!(),
        r#" AND tp.id <> ALL($3) ORDER BY tp."createdAt", tp.id LIMIT $4) tp
            LEFT JOIN "TeacherJobDmConsent" k ON k."profileId" = tp."profileId" ORDER BY tp."createdAt", tp.id"#
    ))
    .bind(&HOME_HIDDEN_TEACHER_LISTING_IDS[..])
    .bind(COVER_CONSENT_VERSION)
    .bind(seen)
    .bind(take)
    .fetch_all(db)
    .await?;
    rows.iter()
        .map(|row| {
            let opt_in: Option<bool> = row.try_get("optIn")?;
            let consent = match opt_in {
                None => None,
                Some(opt_in) => Some(JobDmConsent {
                    opt_in,
                    notice_version: row.try_get("noticeVersion")?,
                    paused_at: row.try_get("pausedAt")?,
                }),
            };
            let name: String = row.try_get("fullName")?;
            Ok(Candidate {
                teacher_profile_id: row.try_get("id")?,
                profile_id: row.try_get("profileId")?,
                first_name: Some(name).filter(|name| !name.is_empty()),
                consent,
            })
        })
        .collect::<Result<_, sqlx::Error>>()
        .map_err(DbError::from)
}

struct DeskState {
    /// Desk messages since the teacher last wrote there.
    unanswered: i32,
    /// Also a message taken back.
    desk_wrote: bool,
    /// A jobs or cover message went out today.
    sent_today: bool,
}

async fn desk_state(
    db: &Db,
    profile: Uuid,
    operator: Uuid,
    now: DbTime,
) -> Result<DeskState, DbError> {
    let today: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM "TeacherJobDmDay" WHERE "profileId" = $1 AND day = $2"#,
    )
    .bind(profile)
    .bind(vn_today(now))
    .fetch_one(db)
    .await?;
    let thread: Option<(i32, bool)> = sqlx::query_as(
        r#"SELECT (SELECT count(*)::int FROM "Message" m
                    WHERE m."conversationId" = c.id AND m."senderProfileId" = $1 AND m."deletedAt" IS NULL
                      AND m."createdAt" > coalesce((SELECT max(t."createdAt") FROM "Message" t WHERE t."conversationId" = c.id
                                                     AND t."senderProfileId" = $2 AND t."deletedAt" IS NULL), 'epoch'::timestamp)),
                  EXISTS (SELECT 1 FROM "Message" d WHERE d."conversationId" = c.id AND d."senderProfileId" = $1)
             FROM "Conversation" c
            WHERE c."buyerProfileId" = $2 AND c."sellerId" = $3 AND c."listingId" IS NULL
            LIMIT 1"#,
    )
    .bind(operator)
    .bind(profile)
    .bind(JOBS_DESK_SELLER_ID)
    .fetch_optional(db)
    .await?;
    let (unanswered, desk_wrote) = thread.unwrap_or_default();
    Ok(DeskState {
        unanswered,
        desk_wrote,
        sent_today: today > 0,
    })
}

/// Switching cover off takes it, and so does every send here. ⛔ Always after the job-message lock.
async fn lock_teacher(tx: &mut Tx<'_>, profile: Uuid) -> Result<(), DbError> {
    lock_job_dm_teacher(tx, profile).await?;
    tx.lock(&LockKey::text(format!("teacher:{profile}"))).await
}

/// The claim: a row if there is none, else a stamp only while never invited and no number was ever given or switched off. An existing
/// row's `updatedAt` stays: the teacher's download dates their contact details by it.
// updatedAt: the new row has it, an existing one keeps its own.
macro_rules! claim {
    () => {
        r#"insert into "TeacherPrivate" ("teacherProfileId", "coverZaloInvitedAt", "updatedAt") values ($1, $2, $2)
  on conflict ("teacherProfileId") do update set "coverZaloInvitedAt" = excluded."coverZaloInvitedAt"
   where "TeacherPrivate"."coverZaloInvitedAt" is null and "TeacherPrivate"."coverZalo" is null and "TeacherPrivate"."coverZaloWithdrawnAt" is null
  returning 1"#
    };
}

async fn write_bell(
    conn: &mut PgConnection,
    teacher: Uuid,
    title: &str,
    body: &str,
    url: &str,
    thread: Option<&str>,
) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, url, "conversationId", read, "createdAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, false, $8)"#,
    )
    .bind(cuid())
    .bind(teacher)
    .bind(ZALO_INVITE_TYPE)
    .bind(title)
    .bind(body)
    .bind(url)
    .bind(thread)
    .bind(DbTime::now())
    .execute(conn)
    .await?;
    Ok(())
}

fn words() -> Result<&'static Words, Error> {
    WORDS
        .as_ref()
        .ok_or_else(|| Error::Other("zalo-invite.json cannot be read".to_owned()))
}

/// What the chat's transaction must find, or divide by zero (SQLSTATE 22012). Separate statements follow the locks, so that each
/// sees what was committed while they were waited for.
const GUARD: &str = r#"select 1 / (case when
        exists (select 1 from kv_store v where v.key = $1 and v.value = to_jsonb('live'::text)
                  and (v.expires_at is null or v.expires_at > now()))
        and exists (select 1 from "TeacherJobDmConsent" k where k."profileId" = $2 and k."optIn"
                  and k."noticeVersion" = any($3::text[]) and k."pausedAt" is null)
        and exists (select 1 from "TeacherProfile" tp join "Listing" l on l.id = tp."listingId"
                     where tp.id = $4 and tp."profileId" = $2 and tp.status = 'live'
                       and tp."coverOpen" and tp."coverConsentVersion" = $5
                       and l.status = 'active' and l.verified and not (tp."listingId" = any($6::text[])))
        and (select count(*) from "Message" m where m."conversationId" = $7 and m."senderProfileId" = $8
               and m."deletedAt" is null
               and m."createdAt" > coalesce((select max(t."createdAt") from "Message" t where t."conversationId" = $7
                                              and t."senderProfileId" = $2 and t."deletedAt" is null), 'epoch'::timestamp)) = 0
        and not exists (select 1 from "Message" r where r."conversationId" = $7 and r."senderProfileId" = $2
                          and r."createdAt" >= $9 and r."deletedAt" is null)
        and not exists (select 1 from "TeacherJobDmDay" j where j."profileId" = $2 and j.day = $10)
      then 1 else 0 end) as ok"#;

/// `abortReason`: the guard's division by zero, or a day row that is there already. Nothing was written.
fn is_held(error: &SendError) -> bool {
    matches!(error, SendError::Db(error) if matches!(error.sqlstate().as_deref(), Some("22012" | "23505")))
}

/// The guard, the claim, the bell, the day row and the message, in one transaction: a message is never without its claim, nor a claim
/// without its message. [`SendResult::Held`]: something changed since the plan, and a later run decides again.
///
/// # Errors
/// A real failure, a lock not given in three seconds included. Nothing was sent then, unless the kind is `CommitUnknown`.
pub async fn invite_in_chat(
    cx: &Cx,
    c: &Candidate,
    operator: Uuid,
    replies_read_at: DbTime,
    now: DbTime,
) -> Result<SendResult, Error> {
    let words = words()?;
    let desk_wrote = desk_state(&cx.db, c.profile_id, operator, now)
        .await?
        .desk_wrote;
    let text = compose_cover_zalo_invite(c.first_name.as_deref(), !desk_wrote)
        .ok_or_else(|| Error::Other("zalo-invite.json cannot be read".to_owned()))?;
    ensure_jobs_desk_seller(&cx.db).await?;
    let thread = eno_base::support_thread::get_or_create_listingless_thread(
        &cx.db,
        c.profile_id,
        JOBS_DESK_SELLER_ID,
        operator,
    )
    .await?;
    let convo = ConvoForSend {
        id: thread.id.clone(),
        buyer_profile_id: c.profile_id,
        seller_profile_id: Some(operator),
        listing_id: None,
        visa_application_id: None,
    };
    let (teacher, teacher_profile, id) = (
        c.profile_id,
        c.teacher_profile_id.clone(),
        thread.id.clone(),
    );
    let sent = insert_message_with::<SendError, _>(
        cx,
        TxOptions::default(),
        &convo,
        operator,
        &text,
        SendOpts::default(),
        move |tx| {
            Box::pin(async move {
                lock_teacher(tx, teacher).await?;
                sqlx::query(GUARD)
                    .bind(JOB_DMS_MODE_KEY)
                    .bind(teacher)
                    .bind(&JOB_DM_ON_VERSIONS[..])
                    .bind(&teacher_profile)
                    .bind(COVER_CONSENT_VERSION)
                    .bind(&HOME_HIDDEN_TEACHER_LISTING_IDS[..])
                    .bind(&id)
                    .bind(operator)
                    .bind(replies_read_at)
                    .bind(vn_today(now))
                    .execute(&mut **tx)
                    .await
                    .map_err(DbError::from)?;
                sqlx::query::<Postgres>(concat!(
                    "with c as (",
                    claim!(),
                    ") select 1 / (select count(*)::int from c) as ok"
                ))
                .bind(&teacher_profile)
                .bind(now)
                .execute(&mut **tx)
                .await
                .map_err(DbError::from)?;
                let url = format!("/messages/{id}");
                write_bell(tx, teacher, &words.title, &words.chat_body, &url, Some(&id)).await?;
                // It is the day's cover message: the key refuses a second.
                sqlx::query(
                    r#"INSERT INTO "TeacherJobDmDay" ("profileId", day, kind, "conversationId", "sentAt") VALUES ($1, $2, 'cover', $3, $4)"#,
                )
                .bind(teacher)
                .bind(vn_today(now))
                .bind(&id)
                .bind(DbTime::now())
                .execute(&mut **tx)
                .await
                .map_err(DbError::from)?;
                Ok(())
            })
        },
    )
    .await;
    match sent {
        Ok(_) => Ok(SendResult::Chat),
        Err(error) => {
            // A thread opened for a message that was not sent would show as an empty one.
            if thread.created {
                drop_empty_thread(&cx.db, &thread.id).await;
            }
            if is_held(&error) {
                Ok(SendResult::Held)
            } else {
                match error {
                    SendError::Db(error) => Err(error.into()),
                    error => Err(Error::Other(format!("cover zalo invite: {error}"))),
                }
            }
        }
    }
}

async fn drop_empty_thread(db: &Db, id: &str) {
    let dropped = sqlx::query(
        r#"DELETE FROM "Conversation" c WHERE c.id = $1 AND NOT EXISTS (SELECT 1 FROM "Message" m WHERE m."conversationId" = c.id)"#,
    )
    .bind(id)
    .execute(db.one_write())
    .await
    .map_err(DbError::from);
    if let Err(error) = dropped {
        tracing::error!(%error, thread = id, "[cover-zalo-invite] empty thread left");
    }
}

/// The bell alone, when no chat message may go out: under the locks, the teacher is looked at again, then the claim and the bell.
///
/// # Errors
/// The database's, or the words cannot be read. Nothing was written then.
pub async fn invite_by_bell(
    db: &Db,
    c: &Candidate,
    replies_read_at: DbTime,
    now: DbTime,
) -> Result<SendResult, Error> {
    let words = words()?;
    let (teacher, teacher_profile) = (c.profile_id, c.teacher_profile_id.clone());
    let sent = db
        .transaction_with(BELL_TX, move |tx| {
            Box::pin(async move {
                lock_teacher(tx, teacher).await?;
                let still: Option<String> = sqlx::query_scalar(concat!(
                    "SELECT tp.id FROM ",
                    invitable!(),
                    r#" AND tp.id = $3 AND tp."profileId" = $4"#
                ))
                .bind(&HOME_HIDDEN_TEACHER_LISTING_IDS[..])
                .bind(COVER_CONSENT_VERSION)
                .bind(&teacher_profile)
                .bind(teacher)
                .fetch_optional(&mut **tx)
                .await?;
                if still.is_none() {
                    return Ok(SendResult::Gone);
                }
                let consent: Option<(bool, bool)> = sqlx::query_as(
                    r#"SELECT "optIn", "pausedAt" IS NOT NULL FROM "TeacherJobDmConsent" WHERE "profileId" = $1"#,
                )
                .bind(teacher)
                .fetch_optional(&mut **tx)
                .await?;
                if consent == Some((true, true)) {
                    return Ok(SendResult::Paused);
                }
                // A reply since the replies were read may be a STOP: it waits for the next read.
                let replied: i64 = sqlx::query_scalar(
                    r#"SELECT count(*) FROM "Message" m JOIN "Conversation" c ON c.id = m."conversationId"
                        WHERE m."senderProfileId" = $1 AND m."deletedAt" IS NULL AND m."createdAt" >= $2
                          AND c."buyerProfileId" = $1 AND c."sellerId" = $3 AND c."listingId" IS NULL"#,
                )
                .bind(teacher)
                .bind(replies_read_at)
                .bind(JOBS_DESK_SELLER_ID)
                .fetch_one(&mut **tx)
                .await?;
                if replied != 0 {
                    return Ok(SendResult::Held);
                }
                let claimed: i32 = sqlx::query_scalar(concat!(
                    "with c as (",
                    claim!(),
                    ") select count(*)::int as n from c"
                ))
                .bind(&teacher_profile)
                .bind(now)
                .fetch_one(&mut **tx)
                .await?;
                if claimed != 1 {
                    return Ok(SendResult::Gone);
                }
                write_bell(tx, teacher, &words.title, &words.bell_body, "/teachers/cover-zalo", None).await?;
                Ok::<_, DbError>(SendResult::Bell)
            })
        })
        .await?;
    Ok(sent)
}

/// What the run asks of the clock.
#[derive(Clone, Copy)]
struct Clock {
    now: fn() -> DbTime,
    /// 21:00 to 08:00 in Vietnam, asked before the run and before each teacher.
    quiet: fn(DbTime) -> bool,
}

const CLOCK: Clock = Clock {
    now: DbTime::now,
    quiet: |at| is_quiet(at.millis()),
};

/// One run. `dry_run` counts who would be told and how, and writes nothing. Without it: under the job-messages run's lock, replies
/// first, then at most [`MAX_PER_RUN`] teachers; one teacher's error is counted and does not stop it.
///
/// # Errors
/// The database's, outside one teacher's send; and a stop of the service between two teachers. What was sent stays.
pub async fn run_cover_zalo_invite(
    cx: &Cx,
    dry_run: bool,
    now: Option<DbTime>,
) -> Result<InviteRun, Error> {
    run_with(cx, dry_run, now.unwrap_or_else(DbTime::now), CLOCK).await
}

async fn run_with(cx: &Cx, dry_run: bool, now: DbTime, clock: Clock) -> Result<InviteRun, Error> {
    let db = &cx.db;
    let mut res = InviteRun {
        dry_run,
        eligible: count_invitable(db).await?,
        ..InviteRun::default()
    };
    let Some(operator) = resolve_jobs_operator_profile_id(db, &cx.config).await? else {
        res.stopped = Some(Stopped::NoOperator);
        return Ok(res);
    };
    if dry_run {
        let live = read_mode(db).await == JobDmsMode::Live;
        res.live = Some(live);
        let mut seen = Vec::new();
        loop {
            let page = load_candidates(db, PAGE, &seen).await?;
            let full = page.len() as i64 == PAGE;
            for c in page {
                let desk = desk_state(db, c.profile_id, operator, (clock.now)()).await?;
                match plan_of(c.consent.as_ref(), live, desk.unanswered, desk.sent_today) {
                    InvitePlan::Chat => res.chat += 1,
                    InvitePlan::Bell => res.bell += 1,
                    InvitePlan::Paused => res.paused += 1,
                }
                seen.push(c.teacher_profile_id);
            }
            if !full {
                break;
            }
        }
        res.left = Some(res.eligible);
        return Ok(res);
    }
    if (clock.quiet)(now) {
        res.stopped = Some(Stopped::Quiet);
        return Ok(res);
    }
    let lock = match take_job_dms_run_lock(db, now).await {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            res.stopped = Some(Stopped::Busy);
            return Ok(res);
        }
        Err(error) => {
            tracing::error!(%error, "[cover-zalo-invite] run lock");
            res.stopped = Some(Stopped::LockError);
            res.failed = 1;
            return Ok(res);
        }
    };
    // In its own task, so that the lock is released also after a panic.
    let own = cx.clone();
    let sent = db
        .run_to_end(async move { send_all(&own, operator, now, clock, res).await })
        .await;
    lock.release(db).await;
    sent
}

/// The run itself, under the lock.
async fn send_all(
    cx: &Cx,
    operator: Uuid,
    now: DbTime,
    clock: Clock,
    mut res: InviteRun,
) -> Result<InviteRun, Error> {
    let db = &cx.db;
    // STOPs and pauses since the last job-messages run are honoured before anything is sent.
    let replies_read_at = (clock.now)();
    let stops = process_stops(db, operator, now).await?;
    // ⛔ A reply that could not be handled stops the run: its teacher would look like one who may get the chat.
    if stops.failed > 0 {
        res.failed = i64::from(stops.failed);
        res.stopped = Some(Stopped::StopsFailed);
        return Ok(res);
    }
    let pending: HashSet<Uuid> = stops.pending;
    res.live = Some(read_mode(db).await == JobDmsMode::Live);
    let mut seen = Vec::new();
    'pages: loop {
        let page = load_candidates(db, PAGE, &seen).await?;
        let full = page.len() as i64 == PAGE;
        for c in page {
            seen.push(c.teacher_profile_id.clone());
            if res.chat + res.bell >= i64::from(MAX_PER_RUN) {
                break 'pages;
            }
            if (clock.quiet)((clock.now)()) {
                res.stopped = Some(Stopped::Quiet);
                break 'pages;
            }
            if db.is_stopping() {
                return Err(Error::Other(format!(
                    "cover zalo invite cut short by a stop after {} chats and {} bells",
                    res.chat, res.bell
                )));
            }
            let out = if pending.contains(&c.profile_id) {
                Ok(SendResult::Held)
            } else {
                invite_one(cx, &c, operator, replies_read_at, clock).await
            };
            match out {
                Ok(SendResult::Chat) => res.chat += 1,
                Ok(SendResult::Bell) => res.bell += 1,
                Ok(SendResult::Paused) => res.paused += 1,
                Ok(SendResult::Held) => res.held += 1,
                Ok(SendResult::Gone) => {}
                Err(error) => {
                    res.failed += 1;
                    // The id and a code only, never a message, which can quote a query.
                    let code = match &error {
                        Error::Db(error) => error
                            .sqlstate()
                            .unwrap_or_else(|| format!("{:?}", error.kind())),
                        _ => "Error".to_owned(),
                    };
                    tracing::error!(profile = %masked(c.profile_id), error = %code, "[cover-zalo-invite] teacher failed — run continues");
                }
            }
        }
        if !full {
            break;
        }
    }
    res.left = Some(count_invitable(db).await?);
    Ok(res)
}

async fn invite_one(
    cx: &Cx,
    c: &Candidate,
    operator: Uuid,
    replies_read_at: DbTime,
    clock: Clock,
) -> Result<SendResult, Error> {
    let live = read_mode(&cx.db).await == JobDmsMode::Live;
    let desk = desk_state(&cx.db, c.profile_id, operator, (clock.now)()).await?;
    match plan_of(c.consent.as_ref(), live, desk.unanswered, desk.sent_today) {
        InvitePlan::Paused => Ok(SendResult::Paused),
        InvitePlan::Chat => invite_in_chat(cx, c, operator, replies_read_at, (clock.now)()).await,
        InvitePlan::Bell => invite_by_bell(&cx.db, c, replies_read_at, (clock.now)()).await,
    }
}

#[cfg(test)]
#[path = "zalo_invite_tests.rs"]
mod tests;
