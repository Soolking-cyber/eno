//! `src/lib/teachers/job-dms/run.ts`; unit `shared:lib/teachers/job-dms#4`, note `shared-lib_teachers_job-dms-4.md`.
//!
//! One run of the job messages: honour the answers, read new posts, expire and purge, match every teacher who has the messages on, then send
//! (live) or record (shadow).
//!
//! ⛔ Shadow is the default, and what a crash of the database falls back to: nothing is sent, and what would be sent is stored for grading.
//! Shadow rows never hold anything back in live. ⛔ A dry run only counts: nothing is written, recorded, sent or asked.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::sync::LazyLock;
use std::time::Duration;

use eno_base::edition::EditionConfig;
use eno_base::review_seat_accounts::not_a_review_seats_listing_filter;
use eno_base::teachers_constants::HOME_HIDDEN_TEACHER_LISTING_IDS;
use eno_base::teachers_cover::COVER_CONSENT_VERSION;
use eno_base::teachers_job_dms_constants::{
    Audience, JOB_DM_DEFAULT_ON, JOB_DM_ON_VERSIONS, JOB_DM_RULES, JOB_DMS_MODE_KEY,
    JOBS_DESK_SELLER_ID, JobDmsMode, JobSource, broadcast_of,
};
use eno_base::teachers_job_dms_replies::{is_keep_reply, is_stop_reply, may_be_opt_out};
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_core::job_listing::job_boards;
use eno_db::sqlx::types::Json;
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{Db, DbError, DbTime, cuid};
use futures_util::FutureExt;
use indexmap::IndexMap;
use js_compat::text::{to_lower_case, utf16_len, utf16_truncate};
use js_compat::{json, number};
use regress::Regex;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::job_dms_compose::{
    DmItem, DmKind, LineSource, TitleFacts, asks_of, compose_dm, pay_text, source_line, title_of,
};
use crate::job_dms_consent::enrol_default_on;
use crate::job_dms_desk::{
    JobDm, SendOutcome, SentJob, honour_stop, masked, pause_job_dms,
    resolve_jobs_operator_profile_id, resume_job_dms, send_job_dm,
};
use crate::job_dms_extract::{
    DenyReason, Employment, JobKind, Pay, PayUnit, RULES_VERSION, ReadOpts, RuleFacts, fold_post,
    read_post, title_names_other_subject,
};
use crate::job_dms_facts::{PostMeta, Verdict, decide};
use crate::job_dms_gates::{MatchJob, MatchTeacher, fit, vn_today};
use crate::job_dms_offer_check::{Jev, OFFER_MIN, OFFER_MODEL, offer_probability};
use crate::match_io::{TEACHING_JOB_SQL, province_to_city_slug};

/// Posts read in one run.
const READ_PER_RUN: usize = 60;
/// Sending stops this long after the start: the lock lives for twenty minutes, the route for fifteen.
const RUN_LIMIT: Duration = Duration::from_secs(12 * 60);
const LOCK_KEY: &str = "job-dms:run";
/// A run that died leaves its lock no longer than this.
const LOCK_LIFE: Duration = Duration::from_secs(1200);
/// A listing older than this is not offered.
const LISTING_DAYS: i64 = 14;
/// The regexes of the rules go back over a text: a longer one than the table of posts allows is worth a line in the log.
const LONG_TEXT: usize = 6000;

/// A job from any source, with its line in the message.
#[derive(Clone, Debug)]
pub struct Job {
    pub facts: MatchJob,
    pub item: DmItem,
    /// What names the same vacancy on LinkedIn and as a listing here: `linkedin:<id>`, or a title of eight words or more, folded.
    pub vacancy: Vec<String>,
}

impl Job {
    fn is_post(&self) -> bool {
        self.facts.key.starts_with(POST)
    }

    fn same_as_any(&self, vacancies: &HashSet<&str>) -> bool {
        self.vacancy.iter().any(|v| vacancies.contains(v.as_str()))
    }
}

const POST: &str = "post:";
const LISTING: &str = "listing:";

#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct ListingRow {
    pub id: String,
    pub title: String,
    pub description: String,
    pub city: String,
    /// Millions of VND a month.
    pub salary_m: Option<i32>,
    /// JSON as text.
    pub attributes: Option<String>,
    pub created_at: DbTime,
    pub seller_id: String,
    pub external_id: Option<String>,
}

/// A job that fits a teacher.
#[derive(Clone, Debug)]
pub struct Pick<'a> {
    pub job: &'a Job,
    pub score: i32,
    /// With the notes behind them.
    pub reasons: Vec<&'static str>,
}

/// What one teacher is offered, the best first, at most `jobs_per_dm` of a kind.
#[derive(Clone, Debug)]
pub struct Plan<'a> {
    pub jobs: Vec<Pick<'a>>,
    pub cover: Vec<Pick<'a>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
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

/// Why a run ended early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    Quiet,
    Ceiling,
    NoOperator,
    Busy,
    LockError,
    /// Out of time, or the service is stopping: the next run goes on.
    Deadline,
}

impl Stopped {
    /// As the answer of the cron route has it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Quiet => "quiet",
            Self::Ceiling => "ceiling",
            Self::NoOperator => "no-operator",
            Self::Busy => "busy",
            Self::LockError => "lock-error",
            Self::Deadline => "deadline",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    Shadow,
    Live,
    Dry,
}

impl RunMode {
    /// As the answer of the cron route has it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shadow => "shadow",
            Self::Live => "live",
            Self::Dry => "dry",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// Teachers paused in this run; `None` if the answers were not read.
    pub paused: Option<u32>,
    /// Pauses nobody lifted, now switched off.
    pub lapsed: Option<u64>,
    /// Teachers who never chose, now switched on by eno.
    pub enrolled: Option<u64>,
    pub stopped: Option<Stopped>,
}

impl RunResult {
    const fn new(mode: RunMode) -> Self {
        Self {
            mode,
            stops: 0,
            read: 0,
            ready: 0,
            held: 0,
            dropped: 0,
            expired: 0,
            teachers: 0,
            sent: 0,
            shadow: 0,
            skipped: 0,
            failed: 0,
            paused: None,
            lapsed: None,
            enrolled: None,
            stopped: None,
        }
    }

    const fn stop(mut self, why: Stopped) -> Self {
        self.stopped = Some(why);
        self
    }
}

/// A count of rows, for [`RunResult`].
fn small(count: impl TryInto<u32>) -> u32 {
    count.try_into().unwrap_or(u32::MAX)
}

/// Shadow unless the store says live: also when it cannot be read.
pub async fn read_mode(db: &Db) -> JobDmsMode {
    match db.kv().get::<Value>(JOB_DMS_MODE_KEY).await {
        Ok(Some(mode)) if mode == "live" => JobDmsMode::Live,
        _ => JobDmsMode::Shadow,
    }
}

/// 21:00 to 08:00 in Vietnam: no message goes out.
#[must_use]
pub fn is_quiet(now_ms: i64) -> bool {
    const HOUR: i64 = 3_600_000;
    let hour = now_ms.saturating_add(7 * HOUR).rem_euclid(24 * HOUR) / HOUR;
    let from = i64::from(JOB_DM_RULES.quiet_from_hour);
    hour >= from || hour < i64::from(JOB_DM_RULES.quiet_to_hour)
}

/// `None` beyond the calendar, and then no row is before or after it.
fn days_before(now: DbTime, days: i64) -> Option<DbTime> {
    DbTime::from_millis(now.millis() - days * DAY_MS)
}

#[derive(Clone, Debug)]
pub struct Stops {
    pub n: u32,
    /// Whose last word may be an opt-out, or could not be handled: nothing is sent to them, and [`enrol_default_on`] leaves them out.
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
struct LastWord {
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
    let rows: Vec<(String, Uuid, String, DbTime, bool, bool)> = sqlx::query_as(REPLIES)
        .bind(JOBS_DESK_SELLER_ID)
        .bind(JOB_DM_DEFAULT_ON)
        .bind(days_before(now, 60))
        .fetch_all(db)
        .await
        .map_err(DbError::from)?;
    let mut teachers = IndexMap::new();
    for (conversation, teacher, body, at, paused, on) in rows {
        let verdict = teachers.entry(teacher).or_insert_with(|| LastWord {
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
            tracing::error!(%error, profile_id = %masked(teacher), "[job-dms] reply");
        }
    }
    // A pause that nobody lifted is a withdrawal; the teacher was told so when it began.
    let lapsed = sqlx::query(
        r#"UPDATE "TeacherJobDmConsent" SET "optIn" = false, "withdrawnAt" = $1, "pausedAt" = NULL, "updatedAt" = $1
            WHERE "optIn" AND "pausedAt" < $2"#,
    )
    .bind(now)
    .bind(days_before(now, JOB_DM_RULES.pause_to_withdraw_days))
    .execute(db.one_write())
    .await
    .map_err(DbError::from)?;
    stops.lapsed = lapsed.rows_affected();
    Ok(stops)
}

/// `[email]`, `[phone]` and `[link]` are what the mailbox reader leaves of contacts.
const CONTACT_MARKS: [&str; 3] = ["[email]", "[phone]", "[link]"];

/// `None` only if it does not compile, and a test says it does.
static SEE_MORE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\bsee (more|less)\b").ok());

const fn is_plain(c: char) -> bool {
    matches!(c, 'a'..='z' | '0'..='9')
}

/// The signature of an ad: its words alone, without contacts, punctuation and "See more", the first 500 letters. Copies in several groups,
/// or forwarded twice, have the same one.
#[must_use]
pub fn text_sig(text: &str) -> String {
    let mut words = fold_post(text);
    for mark in CONTACT_MARKS {
        words = words.replace(mark, " ");
    }
    if let Some(see_more) = SEE_MORE.as_ref() {
        words = see_more.replace_all(&words, " ");
    }
    words.retain(is_plain);
    words.truncate(500);
    let digest = Sha256::digest(words);
    digest.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// A copy held only for its route (a private group, no link, no date, no way to apply) leaves the job to another copy. Any other verdict is
/// about the words, which the copies share. The status says nothing: a held copy is `expired` later.
fn takes_the_job(reason: Option<&str>) -> bool {
    let route = ["group-", "no-link", "undated", "no-apply-path"];
    !reason.is_some_and(|reason| route.iter().any(|why| reason.starts_with(why)))
}

/// A post to read.
#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Unread {
    id: String,
    source: String,
    text: String,
    title: Option<String>,
    company: Option<String>,
    location_text: Option<String>,
    posted_at: Option<DbTime>,
    received_at: DbTime,
    group_public: Option<bool>,
    url: Option<String>,
    apply_text: Option<String>,
}

fn source_of(source: &str) -> JobSource {
    match source {
        "linkedin" => JobSource::Linkedin,
        "intake" => JobSource::Intake,
        _ => JobSource::Fb,
    }
}

impl Unread {
    /// What the rules read. A LinkedIn job's text is its fields already: with them again before it, its place would count twice.
    fn words(&self) -> String {
        if source_of(&self.source) == JobSource::Linkedin {
            return self.text.clone();
        }
        let fields = [&self.title, &self.company, &self.location_text];
        let fields = fields.into_iter().filter_map(Option::as_deref);
        let lines = fields.chain([self.text.as_str()]);
        let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
        lines.join("\n")
    }
}

/// The oldest first; $1 is what a purged post reads. ⛔ Never one of those: read again under new rules, it would lose the signature that the
/// row is kept for.
macro_rules! unread {
    ($where:literal) => {
        concat!(
            r#"SELECT id, source, text, title, company, "locationText", "postedAt", "receivedAt", "groupPublic", url, "applyText"
                 FROM "ExternalJobPost" WHERE text <> $1 AND "#,
            $where,
            r#" ORDER BY "receivedAt", id LIMIT $2"#
        )
    };
}

/// New posts, and those read under older rules that could still be offered. Neither keeps the other waiting: the older ones get what the
/// new ones leave, and never less than half of the run.
async fn posts_to_read(db: &Db, now: DbTime) -> Result<Vec<Unread>, DbError> {
    let most = i64::try_from(READ_PER_RUN).unwrap_or(i64::MAX);
    let mut fresh: Vec<Unread> = sqlx::query_as(unread!("status = 'new'"))
        .bind(PURGED_TEXT)
        .bind(most)
        .fetch_all(db)
        .await?;
    // Of the dropped ones only what the rules refused: a duplicate's job is in its copy, and what was too old still is.
    let mut posts: Vec<Unread> = sqlx::query_as(unread!(
        r#"(status IN ('ready', 'held')
             OR (status = 'dropped' AND "receivedAt" >= $3
                 AND ("statusReason" LIKE 'deny:%' OR "statusReason" LIKE 'kind:%' OR "statusReason" = 'no-place')))
           AND "factsVersion" IS DISTINCT FROM $4"#
    ))
    .bind(PURGED_TEXT)
    .bind(most)
    .bind(days_before(now, JOB_DM_RULES.job_fresh_days))
    .bind(RULES_VERSION)
    .fetch_all(db)
    .await?;
    posts.truncate((READ_PER_RUN - fresh.len().min(READ_PER_RUN)).max(READ_PER_RUN / 2));
    fresh.truncate(READ_PER_RUN - posts.len());
    posts.append(&mut fresh);
    // The earliest copy of a job takes it.
    posts.sort_by(|a, b| (a.received_at, &a.id).cmp(&(b.received_at, &b.id)));
    Ok(posts)
}

/// The signatures that a copy read before this batch has taken, in the last 30 days: a school that posts its ad again a month later still
/// has the vacancy. A copy that is still `new` is a later one.
async fn taken_before(
    db: &Db,
    posts: &[Unread],
    sigs: &[String],
    now: DbTime,
) -> Result<HashSet<String>, DbError> {
    let ids: Vec<&str> = posts.iter().map(|p| p.id.as_str()).collect();
    let earlier: Vec<(String, Option<String>)> = sqlx::query_as(
        r#"SELECT "textSig", "statusReason" FROM "ExternalJobPost"
            WHERE "textSig" = ANY($1) AND id <> ALL($2) AND status <> 'new' AND "receivedAt" >= $3
              AND "statusReason" IS DISTINCT FROM 'duplicate'"#,
    )
    .bind(sigs)
    .bind(ids)
    .bind(days_before(now, JOB_DM_RULES.retention_days))
    .fetch_all(db)
    .await?;
    let taken = earlier
        .into_iter()
        .filter(|(_, reason)| takes_the_job(reason.as_deref()));
    Ok(taken.map(|(sig, _)| sig).collect())
}

fn read_words(text: &str, posted: DbTime, o: ReadOpts<'_>) -> RuleFacts {
    let units = utf16_len(text);
    if units > LONG_TEXT {
        tracing::warn!(units, "[job-dms] a long text");
    }
    read_post(text, posted.millis(), o)
}

/// Work for the regexes, which would hold up every request of its thread.
async fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, Error> {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(|_| Error::Other("[job-dms] reading failed".to_owned()))
}

/// Who says whether a post is an offer.
enum Offers {
    Jev(Box<Jev>),
    #[cfg(test)]
    Scripted(fn(&str) -> Option<f64>),
}

impl Offers {
    async fn probability(&self, text: &str) -> Option<f64> {
        match self {
            Self::Jev(jev) => offer_probability(jev, text).await,
            #[cfg(test)]
            Self::Scripted(answer) => answer(text),
        }
    }
}

/// Reads the posts and counts them; `write` saves what became of each.
async fn read_new_posts(
    db: &Db,
    now: DbTime,
    write: bool,
    offers: &Offers,
    res: &mut RunResult,
) -> Result<(), Error> {
    let posts = posts_to_read(db, now).await?;
    res.read = small(posts.len());
    if posts.is_empty() {
        return Ok(());
    }
    let sigs: Vec<String> = posts.iter().map(|p| text_sig(&p.text)).collect();
    let mut taken = taken_before(db, &posts, &sigs, now).await?;
    for (p, sig) in posts.iter().zip(&sigs) {
        if db.is_stopping() {
            break;
        }
        if taken.contains(sig) {
            res.dropped += 1;
            if write {
                let update = sqlx::query(
                    r#"UPDATE "ExternalJobPost" SET status = 'dropped', "statusReason" = 'duplicate', "textSig" = $2, "factsVersion" = $3, "updatedAt" = $4
                        WHERE id = $1"#,
                )
                .bind(&p.id)
                .bind(sig)
                .bind(RULES_VERSION)
                .bind(now);
                one_row(update.execute(db.one_write()).await)?;
            }
            continue;
        }
        let text = p.words();
        let source = source_of(&p.source);
        let linkedin = source == JobSource::Linkedin;
        let facts = {
            // A forwarded job's title is the subject of an email, which may be anybody's words: only LinkedIn's says what the job is.
            let title = p.title.clone().filter(|_| linkedin);
            let (text, posted) = (text.clone(), p.posted_at.unwrap_or(p.received_at));
            aside(move || {
                let o = ReadOpts {
                    listing: source != JobSource::Fb,
                    title: title.as_deref(),
                    fields_only: linkedin,
                };
                read_words(&text, posted, o)
            })
            .await?
        };
        let meta = PostMeta {
            source,
            posted_at: p.posted_at,
            received_at: p.received_at,
            group_public: p.group_public,
            url: p.url.as_deref(),
            apply_text: p.apply_text.as_deref(),
        };
        let mut d = decide(&facts, &meta, now);
        // LinkedIn's alerts are job adverts, so they are not asked about.
        let offer = if write && d.status == Verdict::Ready && !linkedin {
            offers.probability(&text).await
        } else {
            None
        };
        if let Some(p) = offer.filter(|p| *p < OFFER_MIN) {
            d.status = Verdict::Held;
            d.reason = Some(format!("not-an-offer@{}", number::to_fixed(p, 2)));
        }
        if takes_the_job(d.reason.as_deref()) {
            taken.insert(sig.clone());
        }
        match d.status {
            Verdict::Ready => res.ready += 1,
            Verdict::Held => res.held += 1,
            Verdict::Dropped => res.dropped += 1,
        }
        if !write {
            continue;
        }
        let offer = offer.map(|p| serde_json::json!({ "model": OFFER_MODEL, "p": p }));
        let stored = json::stringify(&serde_json::json!({ "rules": facts, "offer": offer }))?;
        let update = sqlx::query(
            r#"UPDATE "ExternalJobPost" SET status = $2, "statusReason" = $3, "expiresAt" = $4, "factsVersion" = $5, "textSig" = $6, facts = $7::jsonb, "updatedAt" = $8
                WHERE id = $1"#,
        )
        .bind(&p.id)
        .bind(d.status.as_str())
        .bind(&d.reason)
        .bind(d.expires_at)
        .bind(RULES_VERSION)
        .bind(sig)
        .bind(stored)
        .bind(now);
        one_row(update.execute(db.one_write()).await)?;
    }
    Ok(())
}

/// Prisma's `update` fails when its row is gone.
fn one_row(done: Result<sqlx::postgres::PgQueryResult, sqlx::Error>) -> Result<(), DbError> {
    match done?.rows_affected() {
        0 => Err(sqlx::Error::RowNotFound.into()),
        _ => Ok(()),
    }
}

/// How many posts have had their time.
async fn expire_and_purge(db: &Db, now: DbTime) -> Result<u64, DbError> {
    let expired = sqlx::query(
        r#"UPDATE "ExternalJobPost" SET status = 'expired', "updatedAt" = $1 WHERE status IN ('ready', 'held') AND "expiresAt" < $1"#,
    )
    .bind(now)
    .execute(db.one_write())
    .await?;
    purge_job_posts(db, now).await?;
    // A shadow row holds a message with the teacher's name: kept no longer than the posts it names.
    sqlx::query(r#"DELETE FROM "TeacherJobDm" WHERE mode = 'shadow' AND "createdAt" < $1"#)
        .bind(days_before(now, JOB_DM_RULES.retention_days))
        .execute(db.one_write())
        .await?;
    Ok(expired.rows_affected())
}

/// What the text of a purged post reads: the column takes neither NULL nor nothing.
pub const PURGED_TEXT: &str = "[deleted]";

/// ⛔ After 30 days the content of a post goes; its key, signature, status and reason stay, so that the same post is not stored and offered
/// again. After 180 days the row goes too. Every run does this, and every delivery of posts.
///
/// # Errors
/// The database's.
pub async fn purge_job_posts(db: &Db, now: DbTime) -> Result<(), DbError> {
    // The status stays too: marked as expired, a copy that was held for its route would still have to leave the job to another.
    sqlx::query(
        r#"UPDATE "ExternalJobPost" SET text = $1, title = NULL, company = NULL, "locationText" = NULL, url = NULL, "applyText" = NULL, facts = NULL,
                  "sourceName" = '', "sourceRef" = NULL, lang = NULL, "updatedAt" = $2
            WHERE "receivedAt" < $3 AND text <> $1"#,
    )
    .bind(PURGED_TEXT)
    .bind(now)
    .bind(days_before(now, JOB_DM_RULES.retention_days))
    .execute(db.one_write())
    .await?;
    sqlx::query(r#"DELETE FROM "ExternalJobPost" WHERE "receivedAt" < $1"#)
        .bind(days_before(now, JOB_DM_RULES.shell_days))
        .execute(db.one_write())
        .await?;
    Ok(())
}

/// The title as an identity, if it has eight words or more. A shorter one is no proof: two schools look for an "English Teacher".
fn vacancy_title(title: Option<&str>) -> Option<String> {
    let folded = fold_post(title?);
    let words = folded.split(|c| !is_plain(c)).filter(|w| !w.is_empty());
    let words: Vec<&str> = words.collect();
    (words.len() >= 8).then(|| words.join(" "))
}

/// The id of a LinkedIn job, on the alert and on the listing made from it.
fn linkedin_vacancy(key: &str) -> Option<String> {
    let id = key.strip_prefix("linkedin:")?;
    let digits = id.bytes().all(|b| b.is_ascii_digit());
    (digits && (6..=15).contains(&id.len())).then(|| key.to_owned())
}

/// Filed under a job board's own seller with an id of that board. Either one alone proves nothing.
fn imported(seller: &str, external_id: Option<&str>) -> bool {
    let Some(id) = external_id else {
        return false;
    };
    job_boards().iter().any(|board| {
        let own = id.strip_prefix(board.key.as_str());
        board.seller_id == seller && own.is_some_and(|rest| rest.starts_with(':'))
    })
}

/// The job of a ready post, from the facts stored when it was read; `None` for facts of older rules, which a run reads again first.
#[must_use]
pub fn job_from_post(p: &PostRow, f: Option<&RuleFacts>) -> Option<Job> {
    let f = f.filter(|f| f.version == RULES_VERSION)?;
    let cover = f.kind == JobKind::CoverRequest;
    let source = source_of(&p.source);
    let title = title_of(&TitleFacts {
        cover_request: cover,
        employment: &f.employment,
        age_groups: &f.age_groups,
        subjects: &f.subjects,
        places: &f.places,
        languages: &f.languages,
    });
    let when = f.schedule.as_ref().map(|s| s.label.clone());
    let line = match source {
        JobSource::Fb => LineSource::Fb,
        JobSource::Linkedin => LineSource::Linkedin,
        JobSource::Intake => LineSource::Intake,
    };
    let vacancy = if source == JobSource::Linkedin {
        let id = linkedin_vacancy(&format!("linkedin:{}", p.external_key));
        vacancy_title(p.title.as_deref())
            .into_iter()
            .chain(id)
            .collect()
    } else {
        Vec::new()
    };
    let key = format!("{POST}{}", p.id);
    Some(Job {
        item: DmItem {
            key: key.clone(),
            title,
            when: when.filter(|when| !when.is_empty()),
            pay: pay_text(f.pay.as_ref()),
            asks: asks_of(&f.requirements),
            source: source_line(line, Some(&p.source_name)),
            link: p.url.clone(),
            apply: p.apply_text.clone(),
        },
        facts: MatchJob {
            key,
            kind: if cover {
                JobKind::CoverRequest
            } else {
                JobKind::JobOffer
            },
            employment: f.employment.clone(),
            places: f.places.clone(),
            pay: f.pay.clone(),
            schedule: f.schedule.clone(),
            age_groups: f.age_groups.clone(),
            subjects: f.subjects.clone(),
            languages: f.languages.clone(),
            requirements: f.requirements.clone(),
            posted_at: p.posted_at.unwrap_or(p.received_at),
            audience: None,
        },
        vacancy,
    })
}

/// The job of a live listing; `None` for another subject, a refusal, or no place. ⛔ Call it in `spawn_blocking`, as [`read_post`].
#[must_use]
pub fn job_from_listing(l: &ListingRow) -> Option<Job> {
    // The title says what the role is, and that alone.
    if title_names_other_subject(&l.title) {
        return None;
    }
    let attributes = json::parse(l.attributes.as_deref().unwrap_or("null")).unwrap_or_default();
    let attribute = |name| attributes.get(name).and_then(Value::as_str);
    let text = [
        &l.title,
        attribute("salaryText").unwrap_or_default(),
        attribute("jobtype").unwrap_or_default(),
        &l.description,
    ];
    let o = ReadOpts {
        title: Some(&l.title),
        ..ReadOpts::default()
    };
    let f = read_words(&text.join("\n"), l.created_at, o);
    // The importer keeps only jobs for foreigners, so an imported one with a Vietnamese title is no job for Vietnamese teachers.
    let imported = imported(&l.seller_id, l.external_id.as_deref());
    let refused = f
        .deny
        .is_some_and(|deny| deny != DenyReason::VietnameseOriented || !imported);
    if refused || f.mention.is_some() {
        return None;
    }
    let hub = province_to_city_slug(Some(&l.city));
    let mut places = f.places;
    if let Some(hub) = hub {
        places.retain(|place| place != hub);
        places.insert(0, hub.to_owned());
    }
    if places.is_empty() {
        return None;
    }
    let pay = match l.salary_m {
        Some(millions) if millions != 0 => {
            let salary = i64::from(millions) * 1_000_000;
            Some(Pay {
                min: salary,
                max: salary,
                unit: PayUnit::Month,
                text: String::new(),
            })
        }
        _ => f.pay,
    };
    let mut employment = f.employment;
    employment.retain(|kind| *kind != Employment::Cover);
    let id = l.external_id.as_deref().filter(|_| imported);
    let vacancy = vacancy_title(Some(&l.title))
        .into_iter()
        .chain(id.and_then(linkedin_vacancy));
    let key = format!("{LISTING}{}", l.id);
    Some(Job {
        item: DmItem {
            key: key.clone(),
            title: utf16_truncate(&l.title, 120),
            when: None,
            pay: pay_text(pay.as_ref()),
            asks: asks_of(&f.requirements),
            source: source_line(LineSource::Eno, None),
            link: Some(format!("https://eno.vn/listings/{}", l.id)),
            apply: None,
        },
        vacancy: vacancy.collect(),
        facts: MatchJob {
            key,
            kind: JobKind::JobOffer,
            employment,
            places,
            pay,
            schedule: None,
            age_groups: f.age_groups,
            subjects: f.subjects,
            languages: f.languages,
            requirements: f.requirements,
            posted_at: l.created_at,
            audience: broadcast_of(&l.id, &l.title)
                .map(Audience::as_str)
                .map(str::to_owned),
        },
    })
}

/// The vacancies of jobs that were sent before and are not loaded any more, by their key. An alert leaves the jobs after five days, the
/// listing made from it stays for fourteen.
async fn linkedin_ids_of(
    db: &Db,
    sent: &HashSet<String>,
    jobs: &[Job],
) -> Result<HashMap<String, Vec<String>>, DbError> {
    let loaded: HashSet<&str> = jobs.iter().map(|j| j.facts.key.as_str()).collect();
    let gone = |prefix| -> Vec<&str> {
        let gone = sent.iter().filter(|key| !loaded.contains(key.as_str()));
        gone.filter_map(|key| key.strip_prefix(prefix)).collect()
    };
    let (posts, listings) = (gone(POST), gone(LISTING));
    let mut ids = HashMap::new();
    if !posts.is_empty() {
        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
            r#"SELECT id, "externalKey", title FROM "ExternalJobPost" WHERE id = ANY($1) AND source = 'linkedin'"#,
        )
        .bind(posts)
        .fetch_all(db)
        .await?;
        for (id, key, title) in rows {
            let vacancy = linkedin_vacancy(&format!("linkedin:{key}"));
            let vacancy = vacancy.into_iter().chain(vacancy_title(title.as_deref()));
            ids.insert(format!("{POST}{id}"), vacancy.collect());
        }
    }
    if !listings.is_empty() {
        // Without the scope of other listing reads: for the id alone, never to offer or show it.
        let rows: Vec<(String, String, String)> = sqlx::query_as(
            r#"SELECT id, "sellerId", "externalId" FROM "Listing" WHERE id = ANY($1) AND "externalId" LIKE 'linkedin:%'"#,
        )
        .bind(listings)
        .fetch_all(db)
        .await?;
        for (id, seller, external_id) in rows {
            if imported(&seller, Some(&external_id)) {
                let vacancy = linkedin_vacancy(&external_id);
                ids.insert(format!("{LISTING}{id}"), vacancy.into_iter().collect());
            }
        }
    }
    Ok(ids)
}

#[derive(sqlx::FromRow)]
struct ReadyPost {
    #[sqlx(flatten)]
    post: PostRow,
    rules: Option<Value>,
}

/// ⛔ Never a LinkedIn alert: such a job reaches a teacher only as the listing that is made from it.
async fn load_posts(db: &Db, now: DbTime) -> Result<Vec<Job>, DbError> {
    let rows: Vec<ReadyPost> = sqlx::query_as(
        r#"SELECT id, source, "externalKey", "sourceName", title, url, "applyText", "postedAt", "receivedAt", facts -> 'rules' AS rules
             FROM "ExternalJobPost" WHERE status = 'ready' AND "expiresAt" > $1 AND source <> 'linkedin' AND text <> $2
            ORDER BY id LIMIT 2000"#,
    )
    .bind(now)
    .bind(PURGED_TEXT)
    .fetch_all(db)
    .await?;
    let jobs = rows.into_iter().filter_map(|row| {
        let rules = row.rules?;
        if rules.get("version")? != RULES_VERSION {
            return None;
        }
        match serde_json::from_value(rules) {
            Ok(facts) => job_from_post(&row.post, Some(&facts)),
            Err(_) => {
                tracing::error!(post = row.post.id, "[job-dms] facts that cannot be read");
                None
            }
        }
    });
    Ok(jobs.collect())
}

/// The live teaching jobs of eno.vn, through the scope of every listing read. ⛔ Never a store reviewer's test job.
async fn load_listings(cx: &Cx, now: DbTime) -> Result<Vec<Job>, Error> {
    let other = |error: &dyn std::fmt::Display| Error::Other(error.to_string());
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    let scope = EditionScope::new(cx.db.clone(), &edition)
        .scoped_listing(None, false)
        .await
        .map_err(|error| other(&error))?;
    let no_seat = not_a_review_seats_listing_filter("l.").map_err(|error| other(&error))?;
    let mut q = QueryBuilder::<Postgres>::new(
        r#"SELECT l.id, l.title, l.description, l.city, l."salaryM", l.attributes, l."createdAt", l."sellerId", l."externalId"
             FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId"
            WHERE "#,
    );
    q.push(TEACHING_JOB_SQL)
        .push(" AND ")
        .push(no_seat)
        .push(r#" AND l."createdAt" >= "#);
    q.push_bind(days_before(now, LISTING_DAYS));
    let (allowed, hidden) = scope
        .seller
        .map_or((None, None), |sellers| (sellers.r#in, sellers.not_in));
    if let Some(ids) = hidden {
        q.push(r#" AND l."sellerId" <> ALL("#)
            .push_bind(ids)
            .push(")");
    }
    if let Some(ids) = allowed {
        q.push(r#" AND l."sellerId" = ANY("#)
            .push_bind(ids)
            .push(")");
    }
    if let Some(category) = scope.category_not {
        q.push(r#" AND l."categoryId" <> "#).push_bind(category);
    }
    q.push(" ORDER BY l.id LIMIT 500");
    let rows: Vec<ListingRow> = q
        .build_query_as()
        .fetch_all(&cx.db)
        .await
        .map_err(DbError::from)?;
    aside(move || rows.iter().filter_map(job_from_listing).collect()).await
}

struct Teacher {
    id: Uuid,
    /// The whole name; the message takes its first word.
    name: Option<String>,
    facts: MatchTeacher,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct TeacherRow {
    profile_id: Uuid,
    full_name: String,
    lives_in: Option<String>,
    current_city: String,
    teach_areas: Vec<String>,
    job_types: Vec<String>,
    age_groups: Vec<String>,
    subjects: Vec<String>,
    teach_languages: Vec<String>,
    english_level: Option<String>,
    degree_level: Option<String>,
    certificates: Value,
    years_experience: i32,
    expected_salary_m: Option<f64>,
    cover_open: bool,
    cover_consent_version: Option<String>,
    cover_areas: Vec<String>,
    cover_slots: Vec<String>,
    cover_rate_vnd: Option<i32>,
}

impl From<TeacherRow> for Teacher {
    fn from(row: TeacherRow) -> Self {
        let certificates = row.certificates.as_array().into_iter().flatten();
        let types = certificates.filter_map(|c| c.get("type")?.as_str());
        let types = types.filter(|kind| !kind.is_empty()).map(str::to_owned);
        Self {
            id: row.profile_id,
            name: Some(row.full_name).filter(|name| !name.is_empty()),
            facts: MatchTeacher {
                profile_id: row.profile_id.to_string(),
                lives_in: row.lives_in,
                current_city: row.current_city,
                teach_areas: row.teach_areas,
                job_types: row.job_types,
                age_groups: row.age_groups,
                subjects: row.subjects,
                teach_languages: row.teach_languages,
                english_level: row.english_level,
                degree_level: row.degree_level,
                certificates: types.collect(),
                years_experience: row.years_experience,
                expected_salary_m: row.expected_salary_m,
                cover_usable: row.cover_open
                    && row.cover_consent_version.as_deref() == Some(COVER_CONSENT_VERSION),
                cover_areas: row.cover_areas,
                cover_slots: row.cover_slots,
                cover_rate_vnd: row.cover_rate_vnd,
            },
        }
    }
}

/// ⛔ Every live teacher with the messages on and not paused, nobody else.
async fn load_teachers(db: &Db) -> Result<Vec<Teacher>, DbError> {
    let rows: Vec<TeacherRow> = sqlx::query_as(
        r#"SELECT t."profileId", t."fullName", t."livesIn", t."currentCity", coalesce(t."teachAreas", '{}') AS "teachAreas",
                  coalesce(t."jobTypes", '{}') AS "jobTypes", coalesce(t."ageGroups", '{}') AS "ageGroups",
                  coalesce(t.subjects, '{}') AS subjects, coalesce(t."teachLanguages", '{}') AS "teachLanguages",
                  t."englishLevel", t."degreeLevel", t.certificates, t."yearsExperience", t."expectedSalaryM", t."coverOpen",
                  t."coverConsentVersion", coalesce(t."coverAreas", '{}') AS "coverAreas", coalesce(t."coverSlots", '{}') AS "coverSlots",
                  t."coverRateVnd"
             FROM "TeacherProfile" t
             JOIN "Listing" l ON l.id = t."listingId" AND l.status = 'active' AND l.verified
             JOIN "TeacherJobDmConsent" k ON k."profileId" = t."profileId" AND k."optIn" AND k."pausedAt" IS NULL AND k."noticeVersion" = ANY($2)
            WHERE t.status = 'live' AND t."listingId" <> ALL($1)
            ORDER BY t.id LIMIT 2000"#,
    )
    .bind(&HOME_HIDDEN_TEACHER_LISTING_IDS[..])
    .bind(&JOB_DM_ON_VERSIONS[..])
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(Teacher::from).collect())
}

/// What one teacher is offered: what passes every gate and was not offered before, neither itself nor as its copy from the other source.
/// Two listings are two jobs.
///
/// `offered` and `emailed` are job keys; `linkedin_ids` has the vacancies of those that are not among `jobs`.
#[must_use]
pub fn plan_for<'a>(
    t: &MatchTeacher,
    jobs: &'a [Job],
    offered: &HashSet<String>,
    emailed: &HashSet<String>,
    now: DbTime,
    linkedin_ids: &HashMap<String, Vec<String>>,
) -> Plan<'a> {
    let sent = |key: &str| offered.contains(key) || emailed.contains(key);
    let offered_as = |source: &str| -> HashSet<&str> {
        let loaded = jobs.iter().filter(|j| sent(&j.facts.key));
        let loaded = loaded.map(|j| (&j.facts.key, &j.vacancy));
        let gone = offered.iter().chain(emailed);
        let gone = gone.filter_map(|key| Some((key, linkedin_ids.get(key)?)));
        let all = loaded
            .chain(gone)
            .filter(|(key, _)| key.starts_with(source));
        all.flat_map(|(_, vacancy)| vacancy)
            .map(String::as_str)
            .collect()
    };
    let (listed, posted) = (offered_as(LISTING), offered_as(POST));
    let mut plan = Plan {
        jobs: Vec::new(),
        cover: Vec::new(),
    };
    for job in jobs {
        let copies = if job.is_post() { &listed } else { &posted };
        if sent(&job.facts.key) || job.same_as_any(copies) {
            continue;
        }
        let fit = fit(t, &job.facts, now);
        if !fit.ok {
            continue;
        }
        let kind = if job.facts.kind == JobKind::CoverRequest {
            &mut plan.cover
        } else {
            &mut plan.jobs
        };
        let mut reasons = fit.reasons;
        reasons.extend(fit.notes);
        kind.push(Pick {
            job,
            score: fit.score,
            reasons,
        });
    }
    plan.jobs = best_of(plan.jobs);
    plan.cover = best_of(plan.cover);
    plan
}

/// One message: a post gives way to the listing of the same vacancy, which has a page and a pay, and no line is there twice.
fn best_of(mut picks: Vec<Pick<'_>>) -> Vec<Pick<'_>> {
    let listed: HashSet<&str> = picks
        .iter()
        .map(|p| p.job)
        .filter(|job| !job.is_post())
        .flat_map(|job| job.vacancy.iter().map(String::as_str))
        .collect();
    picks.retain(|p| !(p.job.is_post() && p.job.same_as_any(&listed)));
    // Stable: of equal ones the first loaded stays the first.
    picks.sort_by_key(|p| std::cmp::Reverse((p.score, p.job.facts.posted_at)));
    let mut seen = HashSet::new();
    picks.retain(|p| {
        let it = &p.job.item;
        let (pay, when) = (it.pay.as_deref(), it.when.as_deref());
        let line = [&it.title, pay.unwrap_or_default(), when.unwrap_or_default()];
        seen.insert(to_lower_case(&line.join("|")))
    });
    picks.truncate(JOB_DM_RULES.jobs_per_dm);
    picks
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
    /// Only the lock with this token goes, never that of the next run. If it cannot be taken away, its life ends it.
    pub async fn release(self, db: &Db) {
        let released =
            sqlx::query("DELETE FROM kv_store WHERE key = $1 AND value = to_jsonb($2::text)")
                .bind(LOCK_KEY)
                .bind(self.token)
                .execute(db.one_write())
                .await
                .map_err(DbError::from);
        if let Err(error) = released {
            tracing::warn!(%error, "[job-dms] the lock stays until its time is up");
        }
    }
}

/// The lock of this run and of every other job of the desk that reads answers and sends in the same threads. `None`: another one has it.
///
/// # Errors
/// The store cannot be reached. Never read that as "another one has it".
pub async fn take_job_dms_run_lock(db: &Db, now: DbTime) -> Result<Option<RunLock>, DbError> {
    let token = format!("{now}#{}", cuid());
    let won = db
        .kv()
        .set_if_absent(LOCK_KEY, &token, Some(LOCK_LIFE))
        .await?;
    Ok(won.then_some(RunLock { token }))
}

/// One run, to its end also when the caller leaves. `now` is the clock of the rules; what is sent is stamped with the real one.
///
/// # Errors
/// The database's and the scope's. What was sent and written until then stays, and the lock is free again. A message to one
/// teacher that fails is only counted.
pub async fn run_job_dms(cx: Cx, dry_run: bool, now: Option<DbTime>) -> Result<RunResult, Error> {
    let db = cx.db.clone();
    let offers = Offers::Jev(Box::new(Jev::new(&cx.config, cx.fetch.clone())));
    let now = now.unwrap_or_else(DbTime::now);
    let work = async move { run(&cx, dry_run, now, &offers, RUN_LIMIT).await };
    db.run_to_end(work).await
}

async fn run(
    cx: &Cx,
    dry_run: bool,
    now: DbTime,
    offers: &Offers,
    limit: Duration,
) -> Result<RunResult, Error> {
    let mode = match read_mode(&cx.db).await {
        _ if dry_run => RunMode::Dry,
        JobDmsMode::Live => RunMode::Live,
        JobDmsMode::Shadow => RunMode::Shadow,
    };
    let res = RunResult::new(mode);
    if dry_run {
        return run_once(cx, now, offers, limit, res).await;
    }
    let lock = match take_job_dms_run_lock(&cx.db, now).await {
        Ok(Some(lock)) => lock,
        Ok(None) => return Ok(res.stop(Stopped::Busy)),
        Err(error) => {
            tracing::error!(%error, "[job-dms] lock");
            let mut res = res.stop(Stopped::LockError);
            res.failed = 1;
            return Ok(res);
        }
    };
    // The lock is freed also after a panic, as by the `finally` of the TypeScript.
    let done = AssertUnwindSafe(run_once(cx, now, offers, limit, res)).catch_unwind();
    let done = done.await;
    lock.release(&cx.db).await;
    done.unwrap_or_else(|panic| resume_unwind(panic))
}

/// What was sent before, and when. Per teacher unless it says otherwise.
struct Ledger {
    offered: HashMap<Uuid, HashSet<String>>,
    emailed: HashMap<Uuid, HashSet<String>>,
    /// The kinds that went out today.
    today: HashSet<(Uuid, String)>,
    /// Who has had a message of the desk. An empty thread is no introduction.
    greeted: HashSet<Uuid>,
    /// The keys of the last 30 days, of all teachers.
    recent: HashSet<String>,
}

async fn load_ledger(
    db: &Db,
    ids: &[Uuid],
    operator: Uuid,
    live: bool,
    now: DbTime,
) -> Result<Ledger, DbError> {
    let day = vn_today(now);
    let (offers, emails, days, greeted) = tokio::try_join!(
        sqlx::query_as::<_, (Uuid, String, String, String)>(
            r#"SELECT "profileId", "jobKey", kind, day FROM "TeacherJobDm" WHERE "profileId" = ANY($1) AND mode = $2"#,
        )
        .bind(ids)
        .bind(if live { "live" } else { "shadow" })
        .fetch_all(db),
        sqlx::query_as::<_, (Uuid, String, DbTime)>(
            r#"SELECT t."profileId", m."listingId", m."emailedAt" FROM "TeacherJobMatch" m JOIN "TeacherProfile" t ON t.id = m."teacherProfileId"
                WHERE t."profileId" = ANY($1) AND m."emailedAt" IS NOT NULL"#,
        )
        .bind(ids)
        .fetch_all(db),
        sqlx::query_as::<_, (Uuid, String)>(
            r#"SELECT "profileId", kind FROM "TeacherJobDmDay" WHERE "profileId" = ANY($1) AND day = $2"#,
        )
        .bind(ids)
        .bind(&day)
        .fetch_all(db),
        sqlx::query_scalar::<_, Uuid>(
            r#"SELECT c."buyerProfileId" FROM "Conversation" c
                WHERE c."sellerId" = $1 AND c."listingId" IS NULL AND c."buyerProfileId" = ANY($2)
                  AND EXISTS (SELECT 1 FROM "Message" m WHERE m."conversationId" = c.id AND m."senderProfileId" = $3)"#,
        )
        .bind(JOBS_DESK_SELLER_ID)
        .bind(ids)
        .bind(operator)
        .fetch_all(db),
    )?;
    let since = days_before(now, JOB_DM_RULES.retention_days);
    let since_day = since.map(vn_today).unwrap_or_default();
    let mut ledger = Ledger {
        offered: HashMap::new(),
        emailed: HashMap::new(),
        today: HashSet::new(),
        greeted: greeted.into_iter().collect(),
        recent: HashSet::new(),
    };
    if live {
        ledger.today.extend(days);
    }
    for (teacher, key, kind, sent) in offers {
        if !live && sent == day {
            ledger.today.insert((teacher, kind));
        }
        if sent >= since_day {
            ledger.recent.insert(key.clone());
        }
        ledger.offered.entry(teacher).or_default().insert(key);
    }
    for (teacher, listing, at) in emails {
        let key = format!("{LISTING}{listing}");
        if since.is_none_or(|since| at >= since) {
            ledger.recent.insert(key.clone());
        }
        ledger.emailed.entry(teacher).or_default().insert(key);
    }
    Ok(ledger)
}

/// Would-be messages are kept with their text, for grading.
async fn note_in_shadow(
    db: &Db,
    teacher: Uuid,
    kind: DmKind,
    day: &str,
    text: &str,
    jobs: &[&Pick<'_>],
) -> Result<(), DbError> {
    let ids: Vec<String> = jobs.iter().map(|_| cuid()).collect();
    let keys: Vec<&str> = jobs.iter().map(|p| p.job.facts.key.as_str()).collect();
    let scores: Vec<i32> = jobs.iter().map(|p| p.score).collect();
    let reasons: Vec<Json<&[&str]>> = jobs.iter().map(|p| Json(p.reasons.as_slice())).collect();
    sqlx::query(
        r#"INSERT INTO "TeacherJobDm" (id, "profileId", "jobKey", mode, kind, day, score, reasons, preview, "createdAt")
           SELECT j.id, $1, j.key, 'shadow', $2, $3, j.score, j.reasons, $4, $5
             FROM unnest($6::text[], $7::text[], $8::int[], $9::jsonb[]) AS j (id, key, score, reasons)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(teacher)
    .bind(kind.as_str())
    .bind(day)
    .bind(text)
    .bind(DbTime::now())
    .bind(ids)
    .bind(keys)
    .bind(scores)
    .bind(reasons)
    .execute(db.one_write())
    .await?;
    Ok(())
}

async fn run_once(
    cx: &Cx,
    now: DbTime,
    offers: &Offers,
    limit: Duration,
    mut res: RunResult,
) -> Result<RunResult, Error> {
    let db = &cx.db;
    let write = res.mode != RunMode::Dry;
    let live = res.mode == RunMode::Live;
    let Some(operator) = resolve_jobs_operator_profile_id(db, &cx.config).await? else {
        return Ok(res.stop(Stopped::NoOperator));
    };
    // By the real clock: a teacher who writes after this gets no message now.
    let replies_read_at = DbTime::now();
    let started = tokio::time::Instant::now();
    let mut pending = HashSet::new();
    if write {
        // In every mode: a withdrawal never waits for live sending.
        let stops = process_stops(db, operator, now).await?;
        res.stops = stops.n;
        res.paused = Some(stops.paused);
        res.lapsed = Some(stops.lapsed);
        res.failed += stops.failed;
        pending = stops.pending;
    }
    read_new_posts(db, now, write, offers, &mut res).await?;
    if db.is_stopping() {
        return Ok(res.stop(Stopped::Deadline));
    }
    if write {
        res.expired = small(expire_and_purge(db, now).await?);
        // In shadow too: its record is what live would send.
        if is_quiet(now.millis()) {
            return Ok(res.stop(Stopped::Quiet));
        }
        res.enrolled = Some(enrol_default_on(db, now, &pending).await?);
    }
    let (posts, listings, teachers) = tokio::try_join!(
        async { Ok::<_, Error>(load_posts(db, now).await?) },
        load_listings(cx, now),
        async { Ok(load_teachers(db).await?) },
    )?;
    let jobs = [posts, listings].concat();
    res.teachers = small(teachers.len());
    if jobs.is_empty() || teachers.is_empty() {
        return Ok(res);
    }
    let ids: Vec<Uuid> = teachers.iter().map(|t| t.id).collect();
    let mut ledger = load_ledger(db, &ids, operator, live, now).await?;
    let linkedin_ids = linkedin_ids_of(db, &ledger.recent, &jobs).await?;
    let day = vn_today(now);
    let nothing = HashSet::new();
    for t in &teachers {
        if db.is_stopping() {
            return Ok(res.stop(Stopped::Deadline));
        }
        if pending.contains(&t.id) {
            res.skipped += 1;
            continue;
        }
        // Many jobs against many teachers: let the requests of this thread go first.
        tokio::task::yield_now().await;
        let offered = ledger.offered.get(&t.id).unwrap_or(&nothing);
        let emailed = ledger.emailed.get(&t.id).unwrap_or(&nothing);
        let plan = plan_for(&t.facts, &jobs, offered, emailed, now, &linkedin_ids);
        for (kind, picks) in [(DmKind::Cover, &plan.cover), (DmKind::Jobs, &plan.jobs)] {
            if picks.is_empty() {
                continue;
            }
            let today = (t.id, kind.as_str().to_owned());
            if ledger.today.contains(&today) {
                res.skipped += 1;
                continue;
            }
            let items: Vec<DmItem> = picks.iter().map(|p| p.job.item.clone()).collect();
            let first = !ledger.greeted.contains(&t.id);
            let dm = compose_dm(t.name.as_deref(), &items, kind, first);
            if dm.text.is_empty() {
                res.skipped += 1;
                continue;
            }
            let chosen = picks
                .iter()
                .filter(|p| dm.included.contains(&p.job.facts.key));
            let chosen: Vec<&Pick<'_>> = chosen.collect();
            if !write {
                res.shadow += 1;
                continue;
            }
            if !live {
                note_in_shadow(db, t.id, kind, &day, &dm.text, &chosen).await?;
                ledger.today.insert(today);
                res.shadow += 1;
                continue;
            }
            if res.sent >= small(JOB_DM_RULES.max_dms_per_run) {
                return Ok(res.stop(Stopped::Ceiling));
            }
            // Well inside the life of the lock, so that no second run starts while this one sends.
            if started.elapsed() > limit {
                return Ok(res.stop(Stopped::Deadline));
            }
            let jobs = chosen.iter().map(|p| SentJob {
                key: p.job.facts.key.clone(),
                score: p.score,
                reasons: p.reasons.iter().map(|&why| why.to_owned()).collect(),
            });
            let message = JobDm {
                teacher: t.id,
                operator,
                kind,
                day: day.clone(),
                text: dm.text,
                replies_read_at,
                jobs: jobs.collect(),
            };
            match send_job_dm(cx, message).await {
                Ok(SendOutcome::Sent { .. }) => {
                    res.sent += 1;
                    ledger.greeted.insert(t.id);
                    ledger.today.insert(today);
                }
                Ok(SendOutcome::NotSent(_)) => res.skipped += 1,
                Err(error) => {
                    res.failed += 1;
                    tracing::error!(%error, profile_id = %masked(t.id), "[job-dms] send");
                }
            }
        }
    }
    Ok(res)
}

#[cfg(test)]
#[path = "job_dms_run_tests.rs"]
mod tests;
