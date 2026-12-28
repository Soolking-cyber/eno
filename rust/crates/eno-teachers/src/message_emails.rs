//! `src/lib/teachers/message-emails.ts`; unit `shared:lib/teachers#5`, note `shared-lib_teachers-5.md`.
//!
//! Which people are told by email that a chat message waits for them. An episode of a thread starts at its oldest unread message (the
//! anchor) and gets at most three emails, one hour, one day and three days later; a seller of anything else gets the first two. None
//! between 22:00 and 07:00 in Vietnam, none about a message older than a week, at most four a day for one person.
//!
//! ⛔ One row a thread holds the last email about it: when, and the stage with the anchor of its episode (`first@2026-10-12T08:00:00.000Z`).
//! The episode is recorded, never worked out again. Rows of the first version have no anchor.
//!
//! ⛔ Claim before sending: [`claim_message_email`] records the email in one transaction that repeats the whole rule, and
//! [`release_message_email`] undoes it when nothing was sent. The words "teacher" and "school" of the TypeScript are the seller and the
//! buyer of a thread here: [`Audience`] says which sellers.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use eno_base::support_thread::SUPPORT_SELLER_ID;
use eno_base::teachers_constants::TEACHER_LISTING_TYPE;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbErrorKind, DbTime, Tx, TxOptions, sqlx};
use eno_trust::user_blocks::blocked_conversation_ids;
use indexmap::IndexMap;
use js_compat::{date, text};
use serde::Serialize;
use uuid::Uuid;

const MINUTE: i64 = 60 * 1000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Never two emails to one person within this.
const PERSON_GAP: i64 = HOUR;
/// Never two emails about one thread within this. ⛔ At least a day: [`load_emails_last_24h`] counts on it.
pub const THREAD_GAP_MS: i64 = DAY;
const MOST_IN_24_H: usize = 4;
const QUIET_FROM: i64 = 22;
const QUIET_UNTIL: i64 = 7;
/// No claim this close to the quiet hours: its send, repeats included, must be over before they begin.
const QUIET_MARGIN: i64 = 5 * MINUTE;
/// Threads recorded by one email, so that a claim stays small. The others ride with the next.
pub const MAX_THREADS_PER_EMAIL: usize = 50;
/// An older message is not news.
pub const MAX_AGE_MS: i64 = 7 * DAY;
/// Threads read in one run, the newest first.
const MAX_THREADS: i64 = 5000;
/// The quota of the mail service is shared with the sign-in mails.
pub const MAX_SENDS_PER_RUN: u32 = 200;
/// Threads whose messages are read in one statement.
const WINDOWS_AT_ONCE: usize = 500;
const CLAIM_LIMIT: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    /// Teachers, about their profile.
    Teacher,
    /// The owner of any other listing.
    Seller,
}

impl Audience {
    #[must_use]
    pub fn last_stage(self) -> Stage {
        match self {
            Self::Teacher => Stage::Third,
            Self::Seller => Stage::Second,
        }
    }
}

/// Which email of an episode. Where TypeScript says 0, no email yet, this is `None`, which sorts below them all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Stage {
    First = 1,
    Second,
    Third,
}

impl Stage {
    fn word(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Second => "second",
            Self::Third => "third",
        }
    }

    /// The words of the first version read as their stage today.
    fn of(word: &str) -> Option<Self> {
        match word {
            "first" | "new" => Some(Self::First),
            "second" | "reminder" => Some(Self::Second),
            "third" => Some(Self::Third),
            _ => None,
        }
    }

    /// The latest stage due at `now` for an episode that began at `anchor`.
    fn due(anchor: DbTime, now: i64) -> Option<Self> {
        match now - anchor.millis() {
            age if age >= 3 * DAY => Some(Self::Third),
            age if age >= DAY => Some(Self::Second),
            age if age >= HOUR => Some(Self::First),
            _ => None,
        }
    }
}

/// The row of a thread in `TeacherMessageEmailThread`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadLedger {
    pub emailed_at: DbTime,
    pub kind: String,
}

/// A message of the buyer in the unread window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchoolRow {
    pub created_at: DbTime,
    pub deleted_at: Option<DbTime>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadThread {
    pub conversation_id: String,
    /// The seller of the thread.
    pub person: Uuid,
    pub unread: i32,
    /// The last `unread` messages of the buyer, newest first, recalled ones included.
    pub window: Vec<SchoolRow>,
}

/// The row of a person in `TeacherMessageEmailState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EmailState {
    pub last_email_at: Option<DbTime>,
    pub opted_out_at: Option<DbTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Episode {
    pub anchor: DbTime,
    /// The stage it has reached.
    pub stage: Option<Stage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedThread {
    pub conversation_id: String,
    pub stage: Stage,
    /// The row the plan read.
    pub prev: Option<ThreadLedger>,
    /// Of the episode the stage was worked out for. The claim leaves the thread out when it has moved.
    pub anchor: DbTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedEmail {
    pub audience: Audience,
    pub person: Uuid,
    pub due: Vec<PlannedThread>,
    /// Every unread thread of this person, also those not due.
    pub thread_ids: Vec<String>,
    pub had_state: bool,
    pub prev_last_email_at: Option<DbTime>,
}

/// What a claim covers. The email says this, never the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claimed {
    /// Threads recorded at the first, second and third stage.
    pub counts: [u32; 3],
    pub unread_threads: usize,
    pub applied: Vec<PlannedThread>,
}

/// Why a claim's transaction was rolled back.
#[derive(Debug)]
pub enum ClaimError {
    /// Another run, a reader or an unsubscribe was there first.
    Lost,
    Db(DbError),
}

/// Two that insert the same row at once: the second has lost.
impl From<DbError> for ClaimError {
    fn from(error: DbError) -> Self {
        match error.kind() {
            DbErrorKind::UniqueViolation => Self::Lost,
            _ => Self::Db(error),
        }
    }
}

impl From<sqlx::Error> for ClaimError {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

/// When each person got an email in the last 24 hours, in milliseconds.
pub type Times = HashMap<Uuid, HashSet<i64>>;

fn is_quiet_hour(now: i64) -> bool {
    // Vietnam is UTC+7 all year.
    let hour = (now + 7 * HOUR).div_euclid(HOUR).rem_euclid(24);
    !(QUIET_UNTIL..QUIET_FROM).contains(&hour)
}

/// The quiet hours, or five minutes before them. What every decision to send reads.
#[must_use]
pub fn quiet_soon(now: i64) -> bool {
    is_quiet_hour(now) || is_quiet_hour(now + QUIET_MARGIN)
}

fn kind_for(stage: Stage, anchor: DbTime) -> String {
    format!("{}@{anchor}", stage.word())
}

/// The stage and the anchor in a row's `kind`. `read@…`, written by `read_unanswered.rs`, has an anchor and no stage.
#[must_use]
pub fn parse_kind(kind: &str) -> (Option<Stage>, Option<DbTime>) {
    let mut parts = kind.split('@');
    let stage = Stage::of(parts.next().unwrap_or_default());
    // A whole number of milliseconds, far below 2^53.
    #[allow(clippy::cast_possible_truncation)]
    let anchor = parts
        .next()
        .and_then(|at| date::parse(at).ok())
        .filter(|ms| ms.is_finite())
        .and_then(|ms| DbTime::from_millis(ms as i64));
    (stage, anchor)
}

/// The current episode of a thread, from its unread window (newest first) and its row. `None`: nothing to write about.
///
/// ⛔ Whether the person has read since the last email is decided on the whole window; [`MAX_AGE_MS`] trims only what can start an episode.
/// After the last email of an episode, or when an episode grew too old, only a message newer than that email starts another.
#[must_use]
pub fn episode_of(
    window: &[SchoolRow],
    row: Option<&ThreadLedger>,
    now: i64,
    last: Stage,
) -> Option<Episode> {
    let oldest = window.last()?.created_at;
    let fresh = |at: DbTime| now - at.millis() <= MAX_AGE_MS;
    // The oldest message of the last week that is newer than `after`.
    let start = |after: Option<DbTime>| {
        let mut anchors = window.iter().rev().map(|m| m.created_at);
        let anchor = anchors.find(|&at| fresh(at) && after.is_none_or(|after| at > after))?;
        Some(Episode {
            anchor,
            stage: None,
        })
    };
    let episode = match row {
        None => start(None),
        Some(row) => {
            let (stage, anchor) = parse_kind(&row.kind);
            let read_since = match anchor {
                Some(anchor) => anchor < oldest,
                None => row.emailed_at <= oldest,
            };
            let reached = match anchor {
                Some(_) => stage,
                // A row of the first version counts for the stage that was due when its email went out.
                None => stage.max(Stage::due(oldest, row.emailed_at.millis())),
            };
            let anchor = anchor.unwrap_or(oldest);
            if read_since {
                start(None)
            } else if reached < Some(last) && fresh(anchor) {
                Some(Episode {
                    anchor,
                    stage: reached,
                })
            } else {
                start(Some(row.emailed_at))
            }
        }
    }?;
    let standing = |m: &SchoolRow| m.deleted_at.is_none() && m.created_at >= episode.anchor;
    window.iter().any(standing).then_some(episode)
}

/// The bounds of one person, whatever the email is about.
#[must_use]
pub fn may_email(state: Option<&EmailState>, times: Option<&HashSet<i64>>, now: i64) -> bool {
    if state.is_some_and(|state| state.opted_out_at.is_some()) {
        return false;
    }
    let last = state.and_then(|state| state.last_email_at);
    let last = last.map(DbTime::millis);
    if last.is_some_and(|last| now - last < PERSON_GAP) {
        return false;
    }
    let known = |at: &i64| times.is_some_and(|times| times.contains(at));
    // The last email counts, also when no row holds it.
    let unlisted = last.filter(|last| now - last < DAY && !known(last));
    times.map_or(0, HashSet::len) + usize::from(unlisted.is_some()) < MOST_IN_24_H
}

/// The emails due now, one for each person, in the order the threads were read. A dry run counts exactly these.
#[must_use]
pub fn plan_message_emails(
    threads: &[UnreadThread],
    ledger: &HashMap<String, ThreadLedger>,
    states: &HashMap<Uuid, EmailState>,
    times: &Times,
    now: i64,
    audience: Audience,
) -> Vec<PlannedEmail> {
    if quiet_soon(now) {
        return Vec::new();
    }
    let last_stage = audience.last_stage();
    // ⛔ In the order of the first thread: the ceiling of a run cuts this list.
    let mut people: IndexMap<Uuid, Vec<&UnreadThread>> = IndexMap::new();
    for thread in threads {
        people.entry(thread.person).or_default().push(thread);
    }
    let mut plan = Vec::new();
    for (person, threads) in people {
        let state = states.get(&person);
        if !may_email(state, times.get(&person), now) {
            continue;
        }
        let prev_last_email_at = state.and_then(|state| state.last_email_at);
        let within_a_day = |at: DbTime| now - at.millis() < THREAD_GAP_MS;
        let due = threads.iter().filter_map(|thread| {
            let row = ledger.get(&thread.conversation_id);
            if let Some(row) = row
                && (within_a_day(row.emailed_at)
                    // The first version's reminders wrote no row, so its threads wait a day after any email.
                    || (parse_kind(&row.kind).1.is_none()
                        && prev_last_email_at.is_some_and(within_a_day)))
            {
                return None;
            }
            let episode = episode_of(&thread.window, row, now, last_stage)?;
            let stage = Stage::due(episode.anchor, now)?.min(last_stage);
            (Some(stage) > episode.stage).then(|| PlannedThread {
                conversation_id: thread.conversation_id.clone(),
                stage,
                prev: row.cloned(),
                anchor: episode.anchor,
            })
        });
        let due: Vec<_> = due.take(MAX_THREADS_PER_EMAIL).collect();
        if !due.is_empty() {
            plan.push(PlannedEmail {
                audience,
                person,
                due,
                thread_ids: threads.iter().map(|t| t.conversation_id.clone()).collect(),
                had_state: state.is_some(),
                prev_last_email_at,
            });
        }
    }
    plan
}

/// An unread thread as its inbox shows it, before blocks and windows.
#[derive(sqlx::FromRow)]
struct Found {
    id: String,
    person: Uuid,
    unread: i32,
    /// The newest standing message is the buyer's, and the buyer is somebody else.
    waits: bool,
}

/// Newest first. `$1` the support desk's shop, `$2` the listing type of teachers, `$3` for teachers or for the others, `$4` shops left out,
/// `$5` and `$6` only these threads of this seller, `$7` the most.
const FOUND: &str = r#"
    SELECT c.id, c."sellerProfileId" AS person, c."sellerUnread" AS unread,
           coalesce(c."sellerProfileId" <> c."buyerProfileId" AND m."senderProfileId" = c."buyerProfileId", false) AS waits
      FROM public."Conversation" c
      JOIN public."Listing" l ON l.id = c."listingId"
      JOIN public."Profile" seller ON seller.id = c."sellerProfileId"
      JOIN public."Profile" buyer ON buyer.id = c."buyerProfileId"
      LEFT JOIN LATERAL (
           SELECT "senderProfileId" FROM public."Message"
            WHERE "conversationId" = c.id AND "deletedAt" IS NULL
            ORDER BY "createdAt" DESC, id DESC LIMIT 1) m ON true
     WHERE c."sellerUnread" > 0 AND c."sellerId" <> $1 AND c."sellerId" <> ALL($4)
       AND (c."sellerDeletedAt" IS NULL OR c."lastMessageAt" > c."sellerDeletedAt")
       AND CASE WHEN $3
                THEN l."listingType" = $2
                     AND EXISTS (SELECT 1 FROM public."TeacherProfile" t WHERE t."profileId" = c."sellerProfileId" AND t.status = 'live')
                ELSE l."listingType" <> $2 AND seller."enforcementState" <> 'suspended' AND buyer."enforcementState" <> 'suspended'
           END
       AND ($5::text[] IS NULL OR c.id = ANY($5))
       AND ($6::uuid IS NULL OR c."sellerProfileId" = $6)
     ORDER BY c."lastMessageAt" DESC, c.id
     LIMIT $7"#;

/// ⛔ The counter and the messages in one statement: a message that lands between two would shift the window by one. A recalled message
/// stays in it, because recalling does not lower the counter.
const WINDOWS: &str = r#"
    SELECT w."conversationId", w."createdAt", w."deletedAt" FROM (
      SELECT m."conversationId", m."createdAt", m."deletedAt", c."sellerUnread",
             row_number() OVER (PARTITION BY m."conversationId" ORDER BY m."createdAt" DESC, m.id DESC) AS rn
        FROM public."Message" m JOIN public."Conversation" c ON c.id = m."conversationId"
       WHERE m."conversationId" = ANY($1) AND m."senderProfileId" = c."buyerProfileId"
    ) w
    WHERE w.rn <= w."sellerUnread"
    ORDER BY w."conversationId", w.rn"#;

type WindowRow = (String, DbTime, Option<DbTime>);

/// The threads with their windows, without those whose every unread message was recalled.
fn with_windows(found: Vec<Found>, rows: Vec<WindowRow>) -> Vec<UnreadThread> {
    let mut windows: HashMap<String, Vec<SchoolRow>> = HashMap::new();
    for (id, created_at, deleted_at) in rows {
        windows.entry(id).or_default().push(SchoolRow {
            created_at,
            deleted_at,
        });
    }
    let thread = |found: Found| {
        let window = windows.remove(&found.id)?;
        let standing = window.iter().any(|m| m.deleted_at.is_none());
        standing.then_some(UnreadThread {
            conversation_id: found.id,
            person: found.person,
            unread: found.unread,
            window,
        })
    };
    found.into_iter().filter_map(thread).collect()
}

fn ids(found: &[Found]) -> Vec<String> {
    found.iter().map(|found| found.id.clone()).collect()
}

/// Every unread thread of this audience whose last word is the buyer's, newest first. `skip_sellers`: shops never written to.
///
/// # Errors
/// When a query fails.
pub async fn load_unread_threads(
    ctx: &Cx,
    audience: Audience,
    skip_sellers: &[String],
) -> Result<Vec<UnreadThread>, DbError> {
    let db = &ctx.db;
    let mut found: Vec<Found> = sqlx::query_as(FOUND)
        .bind(SUPPORT_SELLER_ID)
        .bind(TEACHER_LISTING_TYPE)
        .bind(audience == Audience::Teacher)
        .bind(skip_sellers)
        .bind(None::<Vec<String>>)
        .bind(None::<Uuid>)
        .bind(MAX_THREADS)
        .fetch_all(db)
        .await?;
    if i64::try_from(found.len()) == Ok(MAX_THREADS) {
        let audience = match audience {
            Audience::Teacher => "teacher",
            Audience::Seller => "seller",
        };
        tracing::error!(
            "[message-emails:{audience}] read capped at {MAX_THREADS} threads — the oldest wait for a later run"
        );
    }
    found.retain(|found| found.waits);
    // The inbox hides a thread with a blocked person, whoever blocked whom.
    let mut hidden: HashMap<Uuid, HashSet<String>> = HashMap::new();
    for person in found.iter().map(|found| found.person) {
        if let std::collections::hash_map::Entry::Vacant(place) = hidden.entry(person) {
            let blocked = blocked_conversation_ids(ctx, person).await?;
            place.insert(blocked.into_iter().collect());
        }
    }
    found.retain(|found| {
        !hidden
            .get(&found.person)
            .is_some_and(|h| h.contains(&found.id))
    });
    let mut windows = Vec::new();
    for ids in ids(&found).chunks(WINDOWS_AT_ONCE) {
        let rows: Vec<WindowRow> = sqlx::query_as(WINDOWS).bind(ids).fetch_all(db).await?;
        windows.extend(rows);
    }
    Ok(with_windows(found, windows))
}

/// The same for the threads of one planned email, inside its claim. ⛔ `blocked` was read before the transaction, which must not wait for
/// a second connection.
async fn reload(
    tx: &mut Tx<'_>,
    email: &PlannedEmail,
    blocked: &HashSet<String>,
) -> Result<Vec<UnreadThread>, DbError> {
    let mut found: Vec<Found> = sqlx::query_as(FOUND)
        .bind(SUPPORT_SELLER_ID)
        .bind(TEACHER_LISTING_TYPE)
        .bind(email.audience == Audience::Teacher)
        .bind(Vec::<String>::new())
        .bind(Some(&email.thread_ids))
        .bind(Some(email.person))
        .bind(None::<i64>)
        .fetch_all(&mut **tx)
        .await?;
    found.retain(|found| found.waits && !blocked.contains(&found.id));
    let mut windows = Vec::new();
    for ids in ids(&found).chunks(WINDOWS_AT_ONCE) {
        let rows: Vec<WindowRow> = sqlx::query_as(WINDOWS)
            .bind(ids)
            .fetch_all(&mut **tx)
            .await?;
        windows.extend(rows);
    }
    Ok(with_windows(found, windows))
}

/// The times at which these people got an email in the last 24 hours. Exact, because no thread gets two within a day; the one email no row
/// holds is in the person's state, which [`may_email`] adds.
///
/// # Errors
/// When the query fails.
pub async fn load_emails_last_24h(db: &Db, people: &[Uuid], now: i64) -> Result<Times, DbError> {
    let mut times = Times::new();
    let Some(since) = DbTime::from_millis(now - DAY).filter(|_| !people.is_empty()) else {
        return Ok(times);
    };
    let rows: Vec<(Uuid, DbTime)> = sqlx::query_as(
        r#"SELECT DISTINCT "profileId", "emailedAt" FROM public."TeacherMessageEmailThread"
            WHERE "profileId" = ANY($1) AND "emailedAt" > $2"#,
    )
    .bind(people)
    .bind(since)
    .fetch_all(db)
    .await?;
    for (person, at) in rows {
        times.entry(person).or_default().insert(at.millis());
    }
    Ok(times)
}

/// Wins the person's row for one email: makes it, or moves the time of the last email on from exactly what the plan read, never past an
/// unsubscribe.
///
/// # Errors
/// [`ClaimError::Lost`] when somebody else was there first.
pub async fn claim_state(
    tx: &mut Tx<'_>,
    person: Uuid,
    had_state: bool,
    prev: Option<DbTime>,
    at: DbTime,
) -> Result<(), ClaimError> {
    if !had_state {
        sqlx::query(
            r#"INSERT INTO public."TeacherMessageEmailState" ("profileId", "lastEmailAt", "updatedAt") VALUES ($1, $2, $2)"#,
        )
        .bind(person)
        .bind(at)
        .execute(&mut **tx)
        .await?;
        return Ok(());
    }
    let moved = sqlx::query(
        r#"UPDATE public."TeacherMessageEmailState" SET "lastEmailAt" = $3, "updatedAt" = $3
            WHERE "profileId" = $1 AND "lastEmailAt" IS NOT DISTINCT FROM $2 AND "optedOutAt" IS NULL"#,
    )
    .bind(person)
    .bind(prev)
    .bind(at)
    .execute(&mut **tx)
    .await?;
    one(moved.rows_affected())
}

fn one(rows: u64) -> Result<(), ClaimError> {
    if rows == 1 {
        Ok(())
    } else {
        Err(ClaimError::Lost)
    }
}

/// The threads of the plan that are still the same episode, at the stage due now.
fn still_due(email: &PlannedEmail, threads: &[UnreadThread], now: i64) -> Vec<PlannedThread> {
    let last = email.audience.last_stage();
    let windows: HashMap<&str, &[SchoolRow]> = threads
        .iter()
        .map(|t| (t.conversation_id.as_str(), t.window.as_slice()))
        .collect();
    let due = email.due.iter().filter_map(|planned| {
        let window = windows.get(planned.conversation_id.as_str())?;
        let episode = episode_of(window, planned.prev.as_ref(), now, last)?;
        // ⛔ Read and written to again since the plan: the stage belongs to an episode that is over.
        if episode.anchor != planned.anchor {
            return None;
        }
        let stage = Stage::due(planned.anchor, now).map_or(planned.stage, |s| s.max(planned.stage));
        Some(PlannedThread {
            stage: stage.min(last),
            ..planned.clone()
        })
    });
    due.collect()
}

async fn record(
    tx: &mut Tx<'_>,
    person: Uuid,
    applied: &[PlannedThread],
    at: DbTime,
) -> Result<(), ClaimError> {
    let new: Vec<_> = applied.iter().filter(|d| d.prev.is_none()).collect();
    if !new.is_empty() {
        let ids: Vec<&str> = new.iter().map(|d| d.conversation_id.as_str()).collect();
        let kinds: Vec<String> = new.iter().map(|d| kind_for(d.stage, d.anchor)).collect();
        let made = sqlx::query(
            r#"INSERT INTO public."TeacherMessageEmailThread" ("conversationId", "profileId", "emailedAt", kind)
               SELECT t.id, $1, $2, t.kind FROM unnest($3::text[], $4::text[]) AS t(id, kind)
               ON CONFLICT DO NOTHING"#,
        )
        .bind(person)
        .bind(at)
        .bind(ids)
        .bind(kinds)
        .execute(&mut **tx)
        .await?;
        if usize::try_from(made.rows_affected()) != Ok(new.len()) {
            return Err(ClaimError::Lost);
        }
    }
    for thread in applied {
        let Some(prev) = &thread.prev else { continue };
        let moved = sqlx::query(
            r#"UPDATE public."TeacherMessageEmailThread" SET "emailedAt" = $4, kind = $5
                WHERE "conversationId" = $1 AND "emailedAt" = $2 AND kind = $3"#,
        )
        .bind(&thread.conversation_id)
        .bind(prev.emailed_at)
        .bind(&prev.kind)
        .bind(at)
        .bind(kind_for(thread.stage, thread.anchor))
        .execute(&mut **tx)
        .await?;
        one(moved.rows_affected())?;
    }
    Ok(())
}

/// Records one email before it is sent, in one transaction: wins the person's row, reads the whole rule again for every unread thread, and
/// records the threads that are still due. `None`: nothing was recorded, and the person is left out of this run.
///
/// # Errors
/// When the database fails for another reason than that somebody else was first.
pub async fn claim_message_email(
    ctx: &Cx,
    email: &PlannedEmail,
    at: DbTime,
) -> Result<Option<Claimed>, DbError> {
    if quiet_soon(at.millis()) {
        return Ok(None);
    }
    let blocked = blocked_conversation_ids(ctx, email.person).await?;
    let blocked: HashSet<String> = blocked.into_iter().collect();
    let email = email.clone();
    let claimed = ctx
        .db
        .transaction_with(TxOptions::limit(CLAIM_LIMIT), move |tx| {
            Box::pin(async move {
                let prev = email.prev_last_email_at;
                claim_state(tx, email.person, email.had_state, prev, at).await?;
                let threads = reload(tx, &email, &blocked).await?;
                let applied = still_due(&email, &threads, at.millis());
                if applied.is_empty() {
                    return Err(ClaimError::Lost);
                }
                record(tx, email.person, &applied, at).await?;
                let mut counts = [0; 3];
                for thread in &applied {
                    counts[thread.stage as usize - 1] += 1;
                }
                Ok(Claimed {
                    counts,
                    unread_threads: threads.len(),
                    applied,
                })
            })
        })
        .await;
    match claimed {
        Ok(claimed) => Ok(Some(claimed)),
        Err(ClaimError::Lost) => Ok(None),
        Err(ClaimError::Db(error)) => Err(error),
    }
}

/// Undoes a claim whose email was refused, so that a later run tries again. ⛔ Each row only while it still holds this claim's time: what a
/// later run has claimed stays.
///
/// # Errors
/// When a query fails. The claim stays then.
pub async fn release_message_email(
    db: &Db,
    person: Uuid,
    prev: Option<DbTime>,
    at: DbTime,
    applied: &[(String, Option<ThreadLedger>)],
) -> Result<(), DbError> {
    let applied = applied.to_vec();
    db.transaction(move |tx| {
        Box::pin(async move {
            // No edit of the person's: `updatedAt` stays.
            sqlx::query(
                r#"UPDATE public."TeacherMessageEmailState" SET "lastEmailAt" = $3 WHERE "profileId" = $1 AND "lastEmailAt" = $2"#,
            )
            .bind(person)
            .bind(at)
            .bind(prev)
            .execute(&mut **tx)
            .await?;
            let made: Vec<&str> = applied
                .iter()
                .filter(|(_, prev)| prev.is_none())
                .map(|(id, _)| id.as_str())
                .collect();
            sqlx::query(
                r#"DELETE FROM public."TeacherMessageEmailThread" WHERE "conversationId" = ANY($1) AND "emailedAt" = $2"#,
            )
            .bind(made)
            .bind(at)
            .execute(&mut **tx)
            .await?;
            for (id, prev) in &applied {
                let Some(prev) = prev else { continue };
                sqlx::query(
                    r#"UPDATE public."TeacherMessageEmailThread" SET "emailedAt" = $3, kind = $4 WHERE "conversationId" = $1 AND "emailedAt" = $2"#,
                )
                .bind(id)
                .bind(at)
                .bind(prev.emailed_at)
                .bind(&prev.kind)
                .execute(&mut **tx)
                .await?;
            }
            Ok(())
        })
    })
    .await
}

/// What a run did.
#[derive(Clone, Debug, Default)]
pub struct RunTotals {
    /// People in the plan.
    pub teachers: usize,
    pub sent: u32,
    pub failed: u32,
    pub invalid: u32,
    pub unknown: u32,
    pub skipped: u32,
    /// Why it ended early.
    pub stopped: Option<String>,
    /// People it did not come to.
    pub left: usize,
}

/// The answer of the job. `eno-cron.sh` prints only its first 200 bytes, so the order of the fields matters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MessageEmailResult {
    pub ok: bool,
    pub teachers: usize,
    pub sent: u32,
    pub failed: u32,
    pub invalid: u32,
    pub unknown: u32,
    pub skipped: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<usize>,
}

/// `unknown` does not make a run red, and a planned pause does not either.
#[must_use]
pub fn message_email_result(run: &RunTotals) -> MessageEmailResult {
    let stopped = run.stopped.as_deref().filter(|why| !why.is_empty());
    MessageEmailResult {
        ok: run.failed == 0 && run.invalid == 0 && stopped.is_none_or(is_pause),
        teachers: run.teachers,
        sent: run.sent,
        failed: run.failed,
        invalid: run.invalid,
        unknown: run.unknown,
        skipped: run.skipped,
        stopped: stopped.map(|why| text::utf16_truncate(why, 40)),
        left: stopped.map(|_| run.left),
    }
}

/// `RUN_PAUSES`: the ceiling of a run and the quiet hours. The next run carries on.
#[must_use]
pub fn is_pause(stopped: &str) -> bool {
    matches!(stopped, "ceiling" | "quiet")
}

#[cfg(test)]
#[path = "message_emails_tests.rs"]
mod tests;
