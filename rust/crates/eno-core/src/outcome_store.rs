//! `src/lib/outcome-store.ts`; unit `shared:lib#36`, note `shared-lib-36.md`.
//!
//! The two tables of outcome sessions (`scripts/outcome-sessions-ddl.mjs`); Prisma does not know them. `SID_RE` is
//! `eno_base::outcome_contract::is_session_id`.
//!
//! A single write takes `db.one_write()`, or `&mut **tx` where it belongs to a larger change.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};

use eno_base::outcome_contract::{
    ActorFlags, ConsentRecord, ListingEvent, ListingState, MessageEvent, SellerReply,
};
use eno_db::{Db, DbError, DbTime};
use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

/// The privacy page states it.
pub const OUTCOME_RETENTION_WEEKS: i32 = 28;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRow {
    pub id: String,
    pub started_at: i64,
    pub channel: String,
    pub family: String,
    pub lang: String,
    pub market: String,
    /// Always None from [`load_cohort_input`]: a withdrawal deletes the row.
    pub consent: Option<ConsentRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingClaim {
    pub session_id: String,
    pub initiated_at: i64,
    pub listing_id: String,
    pub seller_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationClaim {
    pub session_id: String,
    pub initiated_at: i64,
    pub messages: Vec<MessageEvent>,
    pub replies: Vec<SellerReply>,
    /// Always None from [`load_cohort_input`].
    pub qualification_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CohortInput {
    pub sessions: Vec<SessionRow>,
    pub listing_claims: Vec<ListingClaim>,
    /// Every listing of the claiming sellers, so that "first" is judged against their whole history.
    pub seller_listings: Vec<ListingEvent>,
    pub conversation_claims: Vec<ConversationClaim>,
    pub now: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    Listing,
    Contact,
}

#[derive(Clone, Copy, Debug)]
pub struct NewAction<'a> {
    pub session_id: &'a str,
    pub kind: ActionKind,
    pub listing_id: &'a str,
    pub conversation_id: Option<&'a str>,
    pub seller_id: Option<&'a str>,
}

#[derive(Clone, Copy, Debug)]
pub struct NewSession<'a> {
    pub id: &'a str,
    pub channel: &'a str,
    pub family: &'a str,
    pub lang: &'a str,
    pub market: &'a str,
}

/// `false`: the id was there already, and its row stays as it was.
pub async fn insert_session(c: impl PgExecutor<'_>, s: &NewSession<'_>) -> Result<bool, DbError> {
    let done = sqlx::query(
        "INSERT INTO outcome_session (id, channel, family, lang, market) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (id) DO NOTHING",
    )
    .bind(s.id)
    .bind(s.channel)
    .bind(s.family)
    .bind(s.lang)
    .bind(s.market)
    .execute(c)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Withdrawn consent: the session and, by cascade, all it did are deleted, not marked.
pub async fn purge_session(c: impl PgExecutor<'_>, id: &str) -> Result<(), DbError> {
    sqlx::query("DELETE FROM outcome_session WHERE id = $1")
        .bind(id)
        .execute(c)
        .await?;
    Ok(())
}

/// Deletes every session with an action of this person, as the buyer of a thread or the owner of a shop.
///
/// `erasing`, when the account itself goes, also takes other people's records of a contact with this shop: its threads go as well, and a
/// record with a dead thread id could never be found again. Then it must run before the shop and its threads are deleted, in the same
/// transaction.
pub async fn purge_profile_sessions(
    c: impl PgExecutor<'_>,
    profile: Uuid,
    erasing: bool,
) -> Result<(), DbError> {
    sqlx::query(
        r#"DELETE FROM outcome_session WHERE id IN (
             SELECT a.session_id FROM outcome_action a
             WHERE a.seller_id IN (SELECT id FROM "Seller" WHERE "ownerId" = $1)
                OR a.conversation_id IN (SELECT id FROM "Conversation" WHERE "buyerProfileId" = $1)
                OR ($2 AND a.conversation_id IN (
                     SELECT c.id FROM "Conversation" c JOIN "Seller" s ON s.id = c."sellerId" WHERE s."ownerId" = $1)))"#,
    )
    .bind(profile)
    .bind(erasing)
    .execute(c)
    .await?;
    Ok(())
}

/// Deletes sessions older than [`OUTCOME_RETENTION_WEEKS`] and says how many. Zero where the tables do not exist.
///
/// ⛔ Not behind the switch that turns the recording off, or rows would outlive the stated time.
pub async fn purge_expired_outcome_sessions(e: impl PgExecutor<'_>) -> Result<u64, DbError> {
    let done = sqlx::query(
        "DELETE FROM outcome_session WHERE started_at < now() - make_interval(weeks => $1)",
    )
    .bind(OUTCOME_RETENTION_WEEKS)
    .execute(e)
    .await
    .map_err(DbError::from);
    match done {
        Ok(done) => Ok(done.rows_affected()),
        Err(error) if error.sqlstate().as_deref() == Some("42P01") => Ok(0),
        Err(error) => Err(error),
    }
}

/// Postgres keeps microseconds in these columns; JavaScript cuts them off.
fn millis(at: OffsetDateTime) -> i64 {
    DbTime::from(at).millis()
}

fn moment(millis: i64) -> Result<OffsetDateTime, DbError> {
    DbTime::from_millis(millis)
        .map(DbTime::as_utc)
        .ok_or_else(|| sqlx::Error::Encode("a time out of range".into()).into())
}

pub async fn session_started_at(c: impl PgExecutor<'_>, id: &str) -> Result<Option<i64>, DbError> {
    let at: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT started_at FROM outcome_session WHERE id = $1")
            .bind(id)
            .fetch_optional(c)
            .await?;
    Ok(at.map(millis))
}

/// The same action again changes nothing. An unknown session is an error (23503).
pub async fn insert_action(c: impl PgExecutor<'_>, a: &NewAction<'_>) -> Result<(), DbError> {
    let kind = match a.kind {
        ActionKind::Listing => "listing",
        ActionKind::Contact => "contact",
    };
    sqlx::query(
        "INSERT INTO outcome_action (session_id, kind, listing_id, conversation_id, seller_id) VALUES ($1, $2, $3, $4, $5) ON CONFLICT DO NOTHING",
    )
    .bind(a.session_id)
    .bind(kind)
    .bind(a.listing_id)
    .bind(a.conversation_id)
    .bind(a.seller_id)
    .execute(c)
    .await?;
    Ok(())
}

fn listing_state(verified: bool, status: &str) -> ListingState {
    match status {
        "removed" => ListingState::Removed,
        "active" | "sold" | "expired" | "stale" if verified => ListingState::Public,
        // Nothing proves that a hidden one was ever public.
        _ => ListingState::Held,
    }
}

type SessionColumns = (String, OffsetDateTime, String, String, String, String);

#[derive(sqlx::FromRow)]
struct Action {
    session_id: String,
    kind: String,
    listing_id: String,
    conversation_id: Option<String>,
    seller_id: Option<String>,
    initiated_at: OffsetDateTime,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Thread {
    id: String,
    listing_id: Option<String>,
    buyer_profile_id: Uuid,
    seller_id: String,
    seller_profile_id: Option<Uuid>,
    owner_id: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Message {
    id: String,
    conversation_id: String,
    sender_profile_id: Uuid,
    body: String,
    kind: String,
    created_at: DbTime,
}

/// Each once.
fn distinct<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    ids.collect::<HashSet<_>>().into_iter().collect()
}

/// All that the weekly cohorts need about the sessions started in `from..to_exclusive`. Reads only, one statement after the other and not
/// from one snapshot, each at most 200,000 rows.
pub async fn load_cohort_input(
    db: &Db,
    from: i64,
    to_exclusive: i64,
    now: i64,
) -> Result<CohortInput, DbError> {
    let sessions: Vec<SessionColumns> = sqlx::query_as(
        "SELECT id, started_at, channel, family, lang, market FROM outcome_session
         WHERE started_at >= $1 AND started_at < $2 ORDER BY started_at, id LIMIT 200000",
    )
    .bind(moment(from)?)
    .bind(moment(to_exclusive)?)
    .fetch_all(db)
    .await?;
    let mut input = CohortInput {
        sessions: sessions
            .into_iter()
            .map(|(id, at, channel, family, lang, market)| SessionRow {
                id,
                started_at: millis(at),
                channel,
                family,
                lang,
                market,
                consent: None,
            })
            .collect(),
        listing_claims: Vec::new(),
        seller_listings: Vec::new(),
        conversation_claims: Vec::new(),
        now,
    };
    if input.sessions.is_empty() {
        return Ok(input);
    }
    let ids: Vec<&str> = input.sessions.iter().map(|s| s.id.as_str()).collect();
    let actions: Vec<Action> = sqlx::query_as(
        "SELECT session_id, kind, listing_id, conversation_id, seller_id, initiated_at FROM outcome_action
         WHERE session_id = ANY($1) ORDER BY session_id, kind, listing_id LIMIT 200000",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;

    let (listed, contacts): (Vec<Action>, Vec<Action>) =
        actions.into_iter().partition(|a| a.kind == "listing");
    input.listing_claims = listed
        .into_iter()
        .filter_map(|a| {
            Some(ListingClaim {
                seller_id: a.seller_id.filter(|id| !id.is_empty())?,
                initiated_at: millis(a.initiated_at),
                session_id: a.session_id,
                listing_id: a.listing_id,
            })
        })
        .collect();
    input.seller_listings = seller_listings(db, &input.listing_claims).await?;
    input.conversation_claims = conversation_claims(db, contacts).await?;
    Ok(input)
}

async fn seller_listings(db: &Db, claims: &[ListingClaim]) -> Result<Vec<ListingEvent>, DbError> {
    if claims.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(String, String, DbTime, bool, String)> = sqlx::query_as(
        r#"SELECT id, "sellerId", "createdAt", verified, status FROM "Listing"
           WHERE "sellerId" = ANY($1) ORDER BY id LIMIT 200000"#,
    )
    .bind(distinct(claims.iter().map(|c| c.seller_id.as_str())))
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, seller_id, created, verified, status)| ListingEvent {
            flags: ActorFlags::default(),
            seller_id,
            listing_id: id,
            public_at: created.millis(),
            state: listing_state(verified, &status),
            attempt_key: None,
        })
        .collect())
}

/// One claim for each action, so two sessions that claim one thread give two.
async fn conversation_claims(
    db: &Db,
    contacts: Vec<Action>,
) -> Result<Vec<ConversationClaim>, DbError> {
    let contacts: Vec<(String, Action)> = contacts
        .into_iter()
        .filter_map(|mut a| Some((a.conversation_id.take().filter(|id| !id.is_empty())?, a)))
        .collect();
    if contacts.is_empty() {
        return Ok(Vec::new());
    }
    let ids = distinct(contacts.iter().map(|(id, _)| id.as_str()));
    let threads: Vec<Thread> = sqlx::query_as(
        r#"SELECT c.id, c."listingId", c."buyerProfileId", c."sellerId", c."sellerProfileId", s."ownerId"
           FROM "Conversation" c JOIN "Seller" s ON s.id = c."sellerId" WHERE c.id = ANY($1)"#,
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    let rows: Vec<Message> = sqlx::query_as(
        r#"SELECT id, "conversationId", "senderProfileId", body, kind, "createdAt" FROM "Message"
           WHERE "conversationId" = ANY($1) AND "deletedAt" IS NULL ORDER BY "createdAt", id LIMIT 200000"#,
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    let mut messages: HashMap<String, Vec<Message>> = HashMap::new();
    for row in rows {
        let thread = messages.entry(row.conversation_id.clone()).or_default();
        thread.push(row);
    }
    let threads: HashMap<&str, &Thread> = threads.iter().map(|t| (t.id.as_str(), t)).collect();
    let claim = |(id, action): &(String, Action)| {
        let thread = threads.get(id.as_str())?;
        let listing = thread.listing_id.as_deref().filter(|id| !id.is_empty())?;
        let said = messages.get(id).map(Vec::as_slice).unwrap_or_default();
        Some(ConversationClaim {
            session_id: action.session_id.clone(),
            initiated_at: millis(action.initiated_at),
            messages: buyer_messages(thread, listing, said),
            replies: seller_replies(thread, said),
            qualification_at: None,
        })
    };
    Ok(contacts.iter().filter_map(claim).collect())
}

/// What the buyer wrote; for a thread where that is nothing, one message that never arrived.
fn buyer_messages(thread: &Thread, listing: &str, said: &[Message]) -> Vec<MessageEvent> {
    let buyer_id = thread.buyer_profile_id.to_string();
    let seller_id = thread
        .owner_id
        .map_or_else(|| thread.seller_id.clone(), |id| id.to_string());
    let event = |message_id, conversation_id, delivered_at| MessageEvent {
        flags: ActorFlags::default(),
        message_id,
        conversation_id,
        buyer_id: buyer_id.clone(),
        seller_id: seller_id.clone(),
        listing_id: listing.to_owned(),
        delivered_at,
        listing_state: None,
    };
    let mut sent: Vec<MessageEvent> = said
        .iter()
        .filter(|m| m.sender_profile_id == thread.buyer_profile_id)
        .map(|m| {
            event(
                m.id.clone(),
                Some(thread.id.clone()),
                Some(m.created_at.millis()),
            )
        })
        .collect();
    if sent.is_empty() {
        sent.push(event(format!("none:{}", thread.id), None, None));
    }
    sent
}

fn seller_replies(thread: &Thread, said: &[Message]) -> Vec<SellerReply> {
    let Some(seller) = thread.seller_profile_id.or(thread.owner_id) else {
        return Vec::new();
    };
    said.iter()
        .filter(|m| m.sender_profile_id == seller)
        .map(|m| SellerReply {
            at: m.created_at.millis(),
            body: Some(m.body.clone()),
            kind: Some(m.kind.clone()),
            automated: false,
        })
        .collect()
}

#[cfg(test)]
#[path = "outcome_store_tests.rs"]
mod tests;
