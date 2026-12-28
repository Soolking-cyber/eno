//! `src/lib/calls/server/session.ts`; unit `shared:lib/calls/server#2`, note `shared-lib_calls_server-2.md`.
//!
//! A call as the database knows it. Three rules carry everything:
//! - ⛔ A change and its broadcast are one transaction. The broadcast is a hint, and a phone that missed it reads the snapshot.
//! - ⛔ Whether a call still holds its people is decided in SQL at every look ([`fresh`]), never by the sweep, which only tidies up.
//! - ⛔ What can put somebody into a call first takes a lock on every person in it, so "is anyone busy?" and "now they are" cannot mix
//!   with another start.
//!
//! No description, candidate or relay name goes into a log. Whoever gets an ended call back owes it `after_call_ended`: it takes back the
//! relay logins. Both belong in one [`Db::run_to_end`], or a visitor who leaves in between keeps them alive.
#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::BTreeSet, str::FromStr, time::Duration};

use eno_base::{
    app_review_gates::{Gate, Gates},
    calls_types::{CallEndReason, CallMedia, CallRole, CallState, UnknownWord},
};
use eno_core::cx::{Config, Cx, Error};
use eno_db::{
    Db, DbError, DbTime, LockKey, Tx, TxOptions,
    sqlx::{self, FromRow, Row, postgres::PgRow},
};
use hmac::{Hmac, KeyInit, Mac};
use js_compat::{json, number};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

#[cfg(not(test))]
use crate::server_events::{box_event, broadcast, call_topic, ring_topic};
use crate::{
    protocol::{
        CallEvent, MAX_SNAPSHOT_CANDIDATES_PER_NEG, MAX_SNAPSHOT_NEGOTIATIONS, ParseError, Payload,
        ResyncSnapshot, parse_snapshot,
    },
    server_config::{RelayProvider, SWEEP_FRESH_S},
};
#[cfg(test)]
use tests::stand_ins::{box_event, broadcast, call_topic, ring_topic};

/// Of every transaction here.
const LIMIT: Duration = Duration::from_secs(10);
/// The snapshot carries this many, so older ones need not be kept.
const NEGOTIATIONS: i32 = 16;
const _: () = assert!(NEGOTIATIONS as usize == MAX_SNAPSHOT_NEGOTIATIONS);
/// For `caller_commit`, a column of version 1's safety code: it must hold 64 hex digits.
const ZERO_COMMIT: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Whether a row still holds its two people; NULL, so neither this nor its opposite, where an answered call lacks a time it must have.
///
/// - It rings for 45 seconds (`RING_TIMEOUT_S`).
/// - Answered, both sides must have been heard from within 45 seconds. A side on hold gets 150: a phone in the background may miss some.
/// - It must connect within 90 seconds, or two phones that only send signs of life would be busy for ever.
/// - It ends two hours after it connected.
macro_rules! fresh {
    () => {
        "((call_session.state = 'ringing' AND call_session.ringing_at > now() - make_interval(secs => 45))
          OR (call_session.state IN ('accepted', 'ready', 'connected')
              AND call_session.caller_heartbeat_at > now() - make_interval(secs => CASE WHEN call_session.caller_hold THEN 150 ELSE 45 END)
              AND call_session.callee_heartbeat_at > now() - make_interval(secs => CASE WHEN call_session.callee_hold THEN 150 ELSE 45 END)
              AND (CASE WHEN call_session.connected_at IS NULL
                        THEN call_session.accepted_at > now() - make_interval(secs => 90)
                        ELSE call_session.connected_at > now() - make_interval(secs => 7200) END)))"
    };
}

/// What [`CallSessionRow`] reads.
macro_rules! columns {
    () => {
        "id, conversation_id, caller_id, callee_id, media, state, end_reason, protocol_version, relay_provider, caller_tab, callee_tab,
         caller_hold, caller_hold_seq, callee_hold, callee_hold_seq, caller_relay_user, callee_relay_user, caller_caps, callee_caps,
         ringing_at, accepted_at, connected_at, ended_at"
    };
}

/// A row of `call_session`, without the columns nobody reads: the party hashes, the edition, the heartbeats, version 1's safety code.
#[derive(Clone, Debug, PartialEq)]
pub struct CallSessionRow {
    pub id: Uuid,
    pub conversation_id: String,
    /// `None` once the account is erased.
    pub caller_id: Option<Uuid>,
    pub callee_id: Option<Uuid>,
    pub media: CallMedia,
    pub state: CallState,
    pub end_reason: Option<CallEndReason>,
    pub protocol_version: i16,
    pub relay_provider: RelayProvider,
    pub caller_tab: String,
    pub callee_tab: Option<String>,
    pub caller_hold: Option<bool>,
    pub caller_hold_seq: Option<i32>,
    pub callee_hold: Option<bool>,
    pub callee_hold_seq: Option<i32>,
    pub caller_relay_user: Option<String>,
    pub callee_relay_user: Option<String>,
    pub caller_caps: Option<Value>,
    pub callee_caps: Option<Value>,
    pub ringing_at: DbTime,
    pub accepted_at: Option<DbTime>,
    pub connected_at: Option<DbTime>,
    pub ended_at: Option<DbTime>,
}

/// A call that has just ended, as it was before: its state, its relay names and no reason yet.
#[derive(Clone, Debug, PartialEq)]
pub struct EndedCallRow {
    pub row: CallSessionRow,
    /// Measured by the database. `None`: it never connected.
    pub connected_secs: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ended {
    pub call: EndedCallRow,
    pub reason: CallEndReason,
}

impl FromRow<'_, PgRow> for CallSessionRow {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        let time = |column| {
            let time: Option<OffsetDateTime> = row.try_get(column)?;
            Ok::<_, sqlx::Error>(time.map(DbTime::from))
        };
        // JSON's null is stored where a phone sent no report.
        let report = |column| {
            let report: Option<Value> = row.try_get(column)?;
            Ok::<_, sqlx::Error>(report.filter(|report| !report.is_null()))
        };
        let end_reason: Option<&str> = row.try_get("end_reason")?;
        Ok(Self {
            id: row.try_get("id")?,
            conversation_id: row.try_get("conversation_id")?,
            caller_id: row.try_get("caller_id")?,
            callee_id: row.try_get("callee_id")?,
            media: word("media", row.try_get("media")?)?,
            state: word("state", row.try_get("state")?)?,
            end_reason: end_reason
                .map(|text| word("end_reason", text))
                .transpose()?,
            protocol_version: row.try_get("protocol_version")?,
            relay_provider: match row.try_get("relay_provider")? {
                "cloudflare" => RelayProvider::Cloudflare,
                "eno" => RelayProvider::Eno,
                _ => return Err(unknown("relay_provider")),
            },
            caller_tab: row.try_get("caller_tab")?,
            callee_tab: row.try_get("callee_tab")?,
            caller_hold: row.try_get("caller_hold")?,
            caller_hold_seq: row.try_get("caller_hold_seq")?,
            callee_hold: row.try_get("callee_hold")?,
            callee_hold_seq: row.try_get("callee_hold_seq")?,
            caller_relay_user: row.try_get("caller_relay_user")?,
            callee_relay_user: row.try_get("callee_relay_user")?,
            caller_caps: report("caller_caps")?,
            callee_caps: report("callee_caps")?,
            ringing_at: row.try_get::<OffsetDateTime, _>("ringing_at")?.into(),
            accepted_at: time("accepted_at")?,
            connected_at: time("connected_at")?,
            ended_at: time("ended_at")?,
        })
    }
}

impl FromRow<'_, PgRow> for EndedCallRow {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            row: CallSessionRow::from_row(row)?,
            connected_secs: row.try_get("connected_secs")?,
        })
    }
}

fn word<T: FromStr<Err = UnknownWord>>(column: &str, text: &str) -> Result<T, sqlx::Error> {
    text.parse().map_err(|_| unknown(column))
}

fn unknown(column: &str) -> sqlx::Error {
    sqlx::Error::ColumnDecode {
        index: column.to_owned(),
        source: Box::new(UnknownWord),
    }
}

/// Kept in the row when an erased account takes its id out: a lawful question about a person can still be answered, and the table alone
/// does not say who called whom.
///
/// # Errors
/// ⛔ Without a key in production: a plain digest could be tried against every known id, so no call starts then.
fn party_hash(config: &Config, person: Uuid) -> Result<String, Error> {
    let text = format!("eno-call-party:{person}");
    let key = ["IDENTITY_HASH_PEPPER", "SUPABASE_SECRET_KEY"]
        .into_iter()
        .find_map(|name| config.get(name));
    let hash = match key {
        Some(key) => {
            let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes())
                .map_err(|error| Error::Other(format!("calls: the digest key: {error}")))?;
            mac.update(text.as_bytes());
            mac.finalize().into_bytes()
        }
        None if config.get("NODE_ENV") == Some("production") => {
            return Err(Error::Other(
                "calls: IDENTITY_HASH_PEPPER / SUPABASE_SECRET_KEY unset".to_owned(),
            ));
        }
        None => Sha256::digest(text),
    };
    Ok(hash.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Always in the order of the ids, so that two transactions cannot wait for each other.
async fn lock_people(tx: &mut Tx<'_>, people: &[Uuid]) -> Result<(), DbError> {
    for person in people.iter().collect::<BTreeSet<_>>() {
        tx.lock(&LockKey::extended(format!("eno-call-person:{person}")))
            .await?;
    }
    Ok(())
}

/// Whether this person is in a fresh call, on either side, other than `except`.
async fn in_a_call(tx: &mut Tx<'_>, person: Uuid, except: Option<Uuid>) -> Result<bool, DbError> {
    let call: Option<Uuid> = sqlx::query_scalar(concat!(
        "SELECT id FROM public.call_session
          WHERE (caller_id = $1 OR callee_id = $1) AND state <> 'ended' AND ",
        fresh!(),
        " AND ($2::uuid IS NULL OR id <> $2::uuid) LIMIT 1"
    ))
    .bind(person)
    .bind(except)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(call.is_some())
}

/// Read again under the locks: the route looked before the transaction, and a block may have come since. `endCallsBetween` of a block takes
/// the same locks, so whichever commits first, the other sees it.
async fn blocked(tx: &mut Tx<'_>, blocking_on: bool, a: Uuid, b: Uuid) -> Result<bool, DbError> {
    if !blocking_on {
        return Ok(false);
    }
    let block: Option<i32> = sqlx::query_scalar(
        r#"SELECT 1 FROM "ForumUserBlock"
            WHERE ("blockerProfileId" = $1 AND "blockedProfileId" = $2) OR ("blockerProfileId" = $2 AND "blockedProfileId" = $1)
            LIMIT 1"#,
    )
    .bind(a)
    .bind(b)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(block.is_some())
}

/// The switch `ugc-safety`.
fn blocking_on(config: &Config) -> bool {
    let gates = config.get("NEXT_PUBLIC_APP_REVIEW_GATES");
    Gates::parse(gates.unwrap_or_default()).on(Gate::UgcSafety)
}

/// Takes the place of an older holder, whose call is over: nobody gets here while in a fresh one.
async fn take_lock(tx: &mut Tx<'_>, person: Uuid, call: Uuid) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO public.call_lock (profile_id, call_id) VALUES ($1, $2)
         ON CONFLICT (profile_id) DO UPDATE SET call_id = EXCLUDED.call_id, taken_at = now()",
    )
    .bind(person)
    .bind(call)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Tells the phones something of the server's own. An event that breaks the protocol is an error, so nothing of the change is kept.
async fn tell(tx: &mut Tx<'_>, topic: &str, call: Uuid, payload: Payload) -> Result<(), Error> {
    let event = box_event(&call.to_string(), payload).map_err(|error| {
        Error::Other(format!(
            "calls: an event of call {call} breaks the protocol: {error:?}"
        ))
    })?;
    Ok(broadcast(tx, topic, &event).await?)
}

pub async fn load_call(cx: &Cx, id: Uuid) -> Result<Option<CallSessionRow>, DbError> {
    let call = sqlx::query_as(LOAD).bind(id).fetch_optional(&cx.db).await?;
    Ok(call)
}

const LOAD: &str = concat!(
    "SELECT ",
    columns!(),
    " FROM public.call_session WHERE id = $1"
);

/// The reason as this side may hear it.
///
/// ⛔ Of a call nobody answered the caller learns only that: busy, declined and timed out are all `unavailable`. Every reason on its way to
/// a caller passes here. `blocked` stays, because the chat tells both sides of a block as much.
#[must_use]
pub fn end_reason_for(
    reason: Option<CallEndReason>,
    answered: bool,
    role: CallRole,
) -> Option<CallEndReason> {
    use CallEndReason::{Declined, Missed, Unavailable};
    match reason {
        Some(Declined | Missed | Unavailable) if role == CallRole::Caller && !answered => {
            Some(Unavailable)
        }
        other => other,
    }
}

/// `None` for somebody who is not in the call.
#[must_use]
pub fn role_of(row: &CallSessionRow, person: Uuid) -> Option<CallRole> {
    if row.caller_id == Some(person) {
        Some(CallRole::Caller)
    } else if row.callee_id == Some(person) {
        Some(CallRole::Callee)
    } else {
        None
    }
}

#[derive(Clone, Debug)]
pub struct StartInput {
    pub conversation_id: String,
    pub caller_id: Uuid,
    pub callee_id: Uuid,
    pub media: CallMedia,
    pub protocol_version: i16,
    pub relay: RelayProvider,
    pub caller_tab: String,
    pub caller_caps: Option<Value>,
    pub caller_relay_user: String,
    /// The phone's own id for this attempt, see [`abandon_start`].
    pub start_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StartResult {
    /// Every tab of the callee was told.
    Ringing { call_id: Uuid },
    /// The callee is ringing the caller in this conversation right now: answer that call instead.
    Merge { call_id: Uuid },
    /// The callee is in a call. It is stored as an ended one, and the caller hears what a decline sounds like.
    Unavailable(Box<EndedCallRow>),
    /// The caller is in a call.
    BusySelf,
    /// The block came after the route had looked.
    Blocked,
    /// The callee took the consent back after the route had looked.
    ConsentRequired,
    /// The phone gave this start up before it got here.
    Abandoned,
}

pub async fn start_call(cx: &Cx, input: StartInput) -> Result<StartResult, Error> {
    let mut random = [0; 16];
    getrandom::fill(&mut random)
        .map_err(|error| Error::Other(format!("calls: no id for a call: {error}")))?;
    let call_id = uuid::Builder::from_random_bytes(random).into_uuid();
    let config = cx.config.clone();
    cx.db
        .transaction_with(TxOptions::limit(LIMIT), move |tx| {
            Box::pin(async move { start_in(tx, &config, call_id, &input).await })
        })
        .await
}

async fn start_in(
    tx: &mut Tx<'_>,
    config: &Config,
    call_id: Uuid,
    input: &StartInput,
) -> Result<StartResult, Error> {
    let (caller, callee) = (input.caller_id, input.callee_id);
    lock_people(tx, &[caller, callee]).await?;
    if is_abandoned(tx, &input.start_id).await? {
        return Ok(StartResult::Abandoned);
    }
    if let Some(call_id) = rung_by_callee(tx, input).await? {
        return Ok(StartResult::Merge { call_id });
    }
    if blocked(tx, blocking_on(config), caller, callee).await? {
        return Ok(StartResult::Blocked);
    }
    if !has_consent(tx, input).await? {
        return Ok(StartResult::ConsentRequired);
    }
    if in_a_call(tx, caller, None).await? {
        return Ok(StartResult::BusySelf);
    }
    let busy = in_a_call(tx, callee, None).await?;
    let hashes = [party_hash(config, caller)?, party_hash(config, callee)?];
    let row = insert_call(tx, call_id, input, &hashes, busy).await?;
    if busy {
        return Ok(StartResult::Unavailable(Box::new(EndedCallRow {
            row,
            connected_secs: None,
        })));
    }
    take_lock(tx, caller, call_id).await?;
    let ring = Payload::Ring { media: input.media };
    tell(tx, &ring_topic(&callee.to_string()), call_id, ring).await?;
    Ok(StartResult::Ringing { call_id })
}

async fn is_abandoned(tx: &mut Tx<'_>, start_id: &str) -> Result<bool, DbError> {
    let given_up: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM public.call_abandon WHERE start_id = $1")
            .bind(start_id)
            .fetch_optional(&mut **tx)
            .await?;
    Ok(given_up.is_some())
}

async fn rung_by_callee(tx: &mut Tx<'_>, input: &StartInput) -> Result<Option<Uuid>, DbError> {
    let call = sqlx::query_scalar(concat!(
        "SELECT id FROM public.call_session
          WHERE caller_id = $1 AND callee_id = $2 AND conversation_id = $3 AND state = 'ringing' AND ",
        fresh!(),
        " LIMIT 1"
    ))
    .bind(input.callee_id)
    .bind(input.caller_id)
    .bind(&input.conversation_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(call)
}

async fn has_consent(tx: &mut Tx<'_>, input: &StartInput) -> Result<bool, DbError> {
    let consent: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM public.call_consent
          WHERE conversation_id = $1 AND granter_id = $2 AND grantee_id = $3 AND revoked_at IS NULL",
    )
    .bind(&input.conversation_id)
    .bind(input.callee_id)
    .bind(input.caller_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(consent.is_some())
}

/// With `busy` it is born ended. Nothing tidies such a row up later, so it is written without report and relay name.
async fn insert_call(
    tx: &mut Tx<'_>,
    call_id: Uuid,
    input: &StartInput,
    [caller_hash, callee_hash]: &[String; 2],
    busy: bool,
) -> Result<CallSessionRow, Error> {
    let (state, reason) = match busy {
        true => (CallState::Ended, Some(CallEndReason::Unavailable.as_str())),
        false => (CallState::Ringing, None),
    };
    let report = (!busy)
        .then(|| json::stringify(&input.caller_caps))
        .transpose()?;
    let row = sqlx::query_as(concat!(
        "INSERT INTO public.call_session (
           id, conversation_id, caller_id, callee_id, caller_hash, callee_hash, media, state, end_reason, protocol_version, edition,
           relay_provider, caller_tab, start_id, caller_commit, caller_caps, caller_relay_user, caller_heartbeat_at, ended_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'marketplace',
           $11, $12, $13, $14, $15::text::jsonb, $16, now(), CASE WHEN $17 THEN now() END)
         RETURNING ",
        columns!()
    ))
    .bind(call_id)
    .bind(&input.conversation_id)
    .bind(input.caller_id)
    .bind(input.callee_id)
    .bind(caller_hash)
    .bind(callee_hash)
    .bind(input.media.as_str())
    .bind(state.as_str())
    .bind(reason)
    .bind(input.protocol_version)
    .bind(match input.relay {
        RelayProvider::Cloudflare => "cloudflare",
        RelayProvider::Eno => "eno",
    })
    .bind(&input.caller_tab)
    .bind(&input.start_id)
    .bind(ZERO_COMMIT)
    .bind(report)
    .bind((!busy).then_some(&input.caller_relay_user))
    .bind(busy)
    .fetch_one(&mut **tx)
    .await
    .map_err(DbError::from)?;
    Ok(row)
}

#[derive(Clone, Debug)]
pub struct AcceptInput {
    pub call_id: Uuid,
    pub callee_id: Uuid,
    pub tab_id: String,
    pub callee_caps: Option<Value>,
    pub callee_relay_user: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcceptRefusal {
    CallGone,
    CallInProgress,
}

pub async fn accept_call(
    cx: &Cx,
    input: AcceptInput,
) -> Result<Result<CallSessionRow, AcceptRefusal>, Error> {
    let blocking_on = blocking_on(&cx.config);
    cx.db
        .transaction_with(TxOptions::limit(LIMIT), move |tx| {
            Box::pin(async move { accept_in(tx, blocking_on, input).await })
        })
        .await
}

async fn accept_in(
    tx: &mut Tx<'_>,
    blocking_on: bool,
    input: AcceptInput,
) -> Result<Result<CallSessionRow, AcceptRefusal>, Error> {
    let before: Option<CallSessionRow> = sqlx::query_as(LOAD)
        .bind(input.call_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(DbError::from)?;
    let caller = before
        .filter(|row| row.callee_id == Some(input.callee_id))
        .and_then(|row| row.caller_id);
    let Some(caller) = caller else {
        return Ok(Err(AcceptRefusal::CallGone));
    };
    lock_people(tx, &[caller, input.callee_id]).await?;
    if blocked(tx, blocking_on, caller, input.callee_id).await? {
        return Ok(Err(AcceptRefusal::CallGone));
    }
    if in_a_call(tx, input.callee_id, Some(input.call_id)).await? {
        return Ok(Err(AcceptRefusal::CallInProgress));
    }
    let Some(row) = answer(tx, &input).await? else {
        return Ok(Err(AcceptRefusal::CallGone));
    };
    take_lock(tx, input.callee_id, row.id).await?;
    let elsewhere = Payload::AnsweredElsewhere {
        callee_tab_id: input.tab_id.clone(),
    };
    tell(
        tx,
        &ring_topic(&input.callee_id.to_string()),
        row.id,
        elsewhere,
    )
    .await?;
    let accepted = Payload::Accepted {
        callee_tab_id: input.tab_id,
        capabilities: input.callee_caps.filter(|report| !report.is_null()),
    };
    tell(tx, &call_topic(&row.conversation_id), row.id, accepted).await?;
    Ok(Ok(row))
}

/// ⚠️ This one statement is the whole race: another tab that answers, the caller who gives up and the end of the ringing all meet here, and
/// one of them finds the call still ringing.
async fn answer(tx: &mut Tx<'_>, input: &AcceptInput) -> Result<Option<CallSessionRow>, Error> {
    let row = sqlx::query_as(concat!(
        "UPDATE public.call_session
            SET state = 'accepted', accepted_at = now(), callee_tab = $3, callee_caps = $4::text::jsonb, callee_relay_user = $5,
                callee_heartbeat_at = now(), caller_heartbeat_at = GREATEST(caller_heartbeat_at, now() - make_interval(secs => 15))
          WHERE id = $1 AND callee_id = $2 AND state = 'ringing' AND ",
        fresh!(),
        " RETURNING ",
        columns!()
    ))
    .bind(input.call_id)
    .bind(input.callee_id)
    .bind(&input.tab_id)
    .bind(json::stringify(&input.callee_caps)?)
    .bind(&input.callee_relay_user)
    .fetch_optional(&mut **tx)
    .await
    .map_err(DbError::from)?;
    Ok(row)
}

#[derive(Clone, Copy, Debug)]
pub struct EndInput {
    pub call_id: Uuid,
    pub reason: CallEndReason,
    /// Only from one of these. `None`: from any.
    pub from_states: Option<&'static [CallState]>,
    /// Only if this person is in the call.
    pub profile_id: Option<Uuid>,
}

const LIVE: &[CallState] = &[
    CallState::Ringing,
    CallState::Accepted,
    CallState::Ready,
    CallState::Connected,
];

/// `None`: somebody else ended it first, or it is not in such a state, or not this person's.
pub async fn end_call(cx: &Cx, input: EndInput) -> Result<Option<EndedCallRow>, Error> {
    cx.db
        .transaction_with(TxOptions::limit(LIMIT), move |tx| {
            Box::pin(async move { end_call_in(tx, &input).await })
        })
        .await
}

/// [`end_call`] in the caller's transaction. Only what describes the call outlives it.
pub async fn end_call_in(tx: &mut Tx<'_>, input: &EndInput) -> Result<Option<EndedCallRow>, Error> {
    let Some(call) = end_row(tx, input).await? else {
        return Ok(None);
    };
    let row = &call.row;
    // While it rings only the caller listens there, so the reason is the caller's.
    let answered = row.accepted_at.is_some();
    let reason = end_reason_for(Some(input.reason), answered, CallRole::Caller);
    let ended = Payload::Ended {
        reason: reason.unwrap_or(input.reason),
    };
    tell(tx, &call_topic(&row.conversation_id), row.id, ended).await?;
    if let (CallState::Ringing, Some(callee)) = (row.state, row.callee_id) {
        let topic = ring_topic(&callee.to_string());
        tell(tx, &topic, row.id, Payload::Cancel).await?;
    }
    Ok(Some(call))
}

async fn end_row(tx: &mut Tx<'_>, input: &EndInput) -> Result<Option<EndedCallRow>, DbError> {
    let states = input.from_states.unwrap_or(LIVE).iter();
    let before: Option<EndedCallRow> = sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        ", EXTRACT(EPOCH FROM (now() - connected_at))::float8 AS connected_secs
           FROM public.call_session
          WHERE id = $1 AND state <> 'ended' AND state = ANY($2::text[])
            AND ($3::uuid IS NULL OR caller_id = $3::uuid OR callee_id = $3::uuid)
            FOR UPDATE"
    ))
    .bind(input.call_id)
    .bind(states.map(|state| state.as_str()).collect::<Vec<_>>())
    .bind(input.profile_id)
    .fetch_optional(&mut **tx)
    .await?;
    if before.is_none() {
        return Ok(None);
    }
    sqlx::query(
        "UPDATE public.call_session
            SET state = 'ended', end_reason = $2, ended_at = now(), caller_commit = $3, callee_nonce = NULL, caller_reveal = NULL,
                caller_tag = NULL, callee_tag = NULL, caller_caps = NULL, callee_caps = NULL, caller_relay_user = NULL,
                callee_relay_user = NULL
          WHERE id = $1",
    )
    .bind(input.call_id)
    .bind(input.reason.as_str())
    .bind(ZERO_COMMIT)
    .execute(&mut **tx)
    .await?;
    for clear in [
        "DELETE FROM public.call_lock WHERE call_id = $1",
        "DELETE FROM public.call_negotiation WHERE call_id = $1",
        "DELETE FROM public.call_signal_key WHERE call_id = $1",
    ] {
        sqlx::query(clear)
            .bind(input.call_id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(before)
}

#[derive(Clone, Debug)]
pub struct HeartbeatInput {
    pub call_id: Uuid,
    pub profile_id: Uuid,
    pub tab_id: String,
    /// The phone has a connection. The first such sign sets `connected_at`, from which the two hours count.
    pub connected: bool,
}

/// The call after it, or `None` for a tab that is not in a live call.
///
/// ⚠️ A stale call is not revived: its people may be in another one by now.
pub async fn heartbeat(cx: &Cx, input: HeartbeatInput) -> Result<Option<CallSessionRow>, DbError> {
    let db = cx.db.clone();
    cx.db
        .run_to_end(async move {
            let row = sqlx::query_as(concat!(
                "UPDATE public.call_session
                    SET caller_heartbeat_at = CASE WHEN caller_id = $2 AND caller_tab = $3 THEN now() ELSE caller_heartbeat_at END,
                        callee_heartbeat_at = CASE WHEN callee_id = $2 AND callee_tab = $3 THEN now() ELSE callee_heartbeat_at END,
                        state = CASE WHEN $4 AND state IN ('accepted', 'ready') THEN 'connected' ELSE state END,
                        connected_at = CASE WHEN $4 AND connected_at IS NULL AND state IN ('accepted', 'ready', 'connected')
                                            THEN now() ELSE connected_at END
                  WHERE id = $1 AND state <> 'ended' AND ",
                fresh!(),
                " AND ((caller_id = $2 AND caller_tab = $3) OR (callee_id = $2 AND callee_tab = $3))
                 RETURNING ",
                columns!()
            ))
            .bind(input.call_id)
            .bind(input.profile_id)
            .bind(input.tab_id)
            .bind(input.connected)
            .fetch_optional(db.one_write())
            .await?;
            Ok(row)
        })
        .await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayOutcome {
    Relayed,
    /// Its key was used before.
    Duplicate,
    Gone,
    /// Not this side's tab in the call, or not an event of this side.
    WrongTab,
    /// More candidates than a snapshot can carry. Such an event would reach the phone that listens and never one that comes back.
    Full,
}

/// Stores what a phone sent and passes it on, once per key and side. The key counts per side: one that the other phone saw cannot be used
/// up by it.
///
/// The event has been through `sanitize_client_event`.
///
/// # Errors
/// Also for `End` and for what only the server sends, before anything is stored: the route ends the call or refuses them.
pub async fn relay_client_event(
    cx: &Cx,
    call: Uuid,
    person: Uuid,
    event: CallEvent,
) -> Result<RelayOutcome, Error> {
    if event.is_server_kind() || matches!(event.payload, Payload::End { .. }) {
        return Err(not_to_be_relayed(&event));
    }
    cx.db
        .transaction_with(TxOptions::limit(LIMIT), move |tx| {
            Box::pin(async move { relay_in(tx, call, person, &event).await })
        })
        .await
}

fn not_to_be_relayed(event: &CallEvent) -> Error {
    Error::Other(format!("calls: `{}` cannot be relayed", event.kind()))
}

async fn relay_in(
    tx: &mut Tx<'_>,
    call: Uuid,
    person: Uuid,
    event: &CallEvent,
) -> Result<RelayOutcome, Error> {
    let row = live_call(tx, call).await?;
    let Some((row, role)) = row.and_then(|row| role_of(&row, person).map(|role| (row, role)))
    else {
        return Ok(RelayOutcome::Gone);
    };
    // Before the answer no tab of the callee belongs to the call.
    if row.state == CallState::Ringing {
        return Ok(RelayOutcome::Gone);
    }
    let own_tab = match role {
        CallRole::Caller => Some(&row.caller_tab),
        CallRole::Callee => row.callee_tab.as_ref(),
    };
    let allowed = match event.payload {
        Payload::Offer { .. } => role == CallRole::Caller,
        Payload::Answer { .. } | Payload::Ready | Payload::RestartRequest => {
            role == CallRole::Callee
        }
        _ => true,
    };
    if own_tab != Some(&event.tab_id) || !allowed {
        return Ok(RelayOutcome::WrongTab);
    }
    // Looked at before the key is spent. The lock on the row, which every event of the call takes first, keeps the count true.
    if let Payload::Candidates(batch) = &event.payload {
        let held = held_candidates(tx, call, negotiation(event)?, role).await?;
        if usize::try_from(held).unwrap_or(0) + batch.len() > MAX_SNAPSHOT_CANDIDATES_PER_NEG {
            return Ok(RelayOutcome::Full);
        }
    }
    if !spend_key(tx, call, role, &event.idempotency_key).await? {
        return Ok(RelayOutcome::Duplicate);
    }
    store_event(tx, call, role, event).await?;
    broadcast(tx, &call_topic(&row.conversation_id), event).await?;
    Ok(RelayOutcome::Relayed)
}

/// `negId`, which every event that gets this far with a use for it has.
fn negotiation(event: &CallEvent) -> Result<i32, Error> {
    let id = event.neg_id.and_then(|id| i32::try_from(id).ok());
    id.ok_or_else(|| not_to_be_relayed(event))
}

async fn live_call(tx: &mut Tx<'_>, call: Uuid) -> Result<Option<CallSessionRow>, DbError> {
    let row = sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM public.call_session WHERE id = $1 AND state <> 'ended' AND ",
        fresh!(),
        " FOR UPDATE"
    ))
    .bind(call)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row)
}

async fn held_candidates(
    tx: &mut Tx<'_>,
    call: Uuid,
    negotiation: i32,
    role: CallRole,
) -> Result<i32, DbError> {
    let held: Option<i32> = sqlx::query_scalar(match role {
        CallRole::Caller => {
            "SELECT jsonb_array_length(caller_candidates) FROM public.call_negotiation WHERE call_id = $1 AND neg_id = $2"
        }
        CallRole::Callee => {
            "SELECT jsonb_array_length(callee_candidates) FROM public.call_negotiation WHERE call_id = $1 AND neg_id = $2"
        }
    })
    .bind(call)
    .bind(negotiation)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(held.unwrap_or(0))
}

/// `false`: this side has used it.
async fn spend_key(
    tx: &mut Tx<'_>,
    call: Uuid,
    role: CallRole,
    key: &str,
) -> Result<bool, DbError> {
    let done = sqlx::query(
        "INSERT INTO public.call_signal_key (call_id, sender, idem) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(call)
    .bind(role.as_str())
    .bind(key)
    .execute(&mut **tx)
    .await?;
    Ok(done.rows_affected() > 0)
}

async fn store_event(
    tx: &mut Tx<'_>,
    call: Uuid,
    role: CallRole,
    event: &CallEvent,
) -> Result<(), Error> {
    let write = match &event.payload {
        Payload::Ready => sqlx::query(
            "UPDATE public.call_session SET state = 'ready', ready_at = COALESCE(ready_at, now()) WHERE id = $1 AND state = 'accepted'",
        )
        .bind(call),
        Payload::Offer {
            sdp,
            codec_plan,
            capabilities,
        } => {
            let about = json!({ "codecPlan": codec_plan, "capabilities": capabilities });
            sqlx::query(
                "INSERT INTO public.call_negotiation (call_id, neg_id, offer_sdp, offer_meta) VALUES ($1, $2, $3, $4::text::jsonb)
                 ON CONFLICT (call_id, neg_id)
                 DO UPDATE SET offer_sdp = EXCLUDED.offer_sdp, offer_meta = EXCLUDED.offer_meta, updated_at = now()",
            )
            .bind(call)
            .bind(negotiation(event)?)
            .bind(sdp)
            .bind(json::stringify(&about)?)
        }
        Payload::Answer { sdp } => sqlx::query(
            "INSERT INTO public.call_negotiation (call_id, neg_id, answer_sdp) VALUES ($1, $2, $3)
             ON CONFLICT (call_id, neg_id) DO UPDATE SET answer_sdp = EXCLUDED.answer_sdp, updated_at = now()",
        )
        .bind(call)
        .bind(negotiation(event)?)
        .bind(sdp),
        Payload::Candidates(batch) => sqlx::query(match role {
            CallRole::Caller => {
                "INSERT INTO public.call_negotiation (call_id, neg_id, caller_candidates) VALUES ($1, $2, $3::text::jsonb)
                 ON CONFLICT (call_id, neg_id) DO UPDATE
                 SET caller_candidates = call_negotiation.caller_candidates || EXCLUDED.caller_candidates, updated_at = now()"
            }
            CallRole::Callee => {
                "INSERT INTO public.call_negotiation (call_id, neg_id, callee_candidates) VALUES ($1, $2, $3::text::jsonb)
                 ON CONFLICT (call_id, neg_id) DO UPDATE
                 SET callee_candidates = call_negotiation.callee_candidates || EXCLUDED.callee_candidates, updated_at = now()"
            }
        })
        .bind(call)
        .bind(negotiation(event)?)
        .bind(json::stringify(batch)?),
        // An older one that comes late is passed on but not kept. A number too large for the column is an error, as in TypeScript.
        Payload::Hold { seq } | Payload::Resume { seq } => sqlx::query(match role {
            CallRole::Caller => {
                "UPDATE public.call_session SET caller_hold = $2, caller_hold_seq = $3
                  WHERE id = $1 AND (caller_hold_seq IS NULL OR caller_hold_seq < $3)"
            }
            CallRole::Callee => {
                "UPDATE public.call_session SET callee_hold = $2, callee_hold_seq = $3
                  WHERE id = $1 AND (callee_hold_seq IS NULL OR callee_hold_seq < $3)"
            }
        })
        .bind(call)
        .bind(matches!(event.payload, Payload::Hold { .. }))
        .bind(i64::try_from(*seq).unwrap_or(i64::MAX)),
        // The callee repeats it until it is heard.
        Payload::RestartRequest => return Ok(()),
        _ => return Err(not_to_be_relayed(event)),
    };
    write.execute(&mut **tx).await.map_err(DbError::from)?;
    if let Payload::Offer { .. } = event.payload {
        // A phone that starts over again and again must not fill the table.
        sqlx::query("DELETE FROM public.call_negotiation WHERE call_id = $1 AND neg_id < $2")
            .bind(call)
            .bind(negotiation(event)? - NEGOTIATIONS)
            .execute(&mut **tx)
            .await
            .map_err(DbError::from)?;
    }
    Ok(())
}

/// One attempt of a call's phones to connect, as stored.
#[derive(Clone, Debug)]
struct NegRow {
    neg_id: i32,
    offer_sdp: Option<String>,
    /// `{ codecPlan, capabilities }`, each null when the phone sent none.
    offer_meta: Option<Value>,
    answer_sdp: Option<String>,
    caller_candidates: Value,
    callee_candidates: Value,
}

impl FromRow<'_, PgRow> for NegRow {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            neg_id: row.try_get("neg_id")?,
            offer_sdp: row.try_get("offer_sdp")?,
            offer_meta: row.try_get("offer_meta")?,
            answer_sdp: row.try_get("answer_sdp")?,
            caller_candidates: row.try_get("caller_candidates")?,
            callee_candidates: row.try_get("callee_candidates")?,
        })
    }
}

/// What this side may see of the call.
///
/// # Errors
/// When what is stored is not a snapshot a phone would take: another version of the protocol, a text over its limit.
fn build_snapshot(
    row: &CallSessionRow,
    role: CallRole,
    mut negotiations: Vec<NegRow>,
) -> Result<ResyncSnapshot, ParseError> {
    negotiations.sort_by_key(|negotiation| negotiation.neg_id);
    let filled = |sdp: &Option<String>| sdp.clone().filter(|sdp| !sdp.is_empty());
    let mut newest = negotiations.iter().rev();
    let offer = newest.find_map(|n| {
        let mut offer = json!({ "negId": n.neg_id, "sdp": filled(&n.offer_sdp)? });
        for key in ["codecPlan", "capabilities"] {
            let about = n.offer_meta.as_ref().and_then(|meta| meta.get(key));
            set(&mut offer, key, about);
        }
        Some(offer)
    });
    let mut newest = negotiations.iter().rev();
    let answer =
        newest.find_map(|n| Some(json!({ "negId": n.neg_id, "sdp": filled(&n.answer_sdp)? })));
    let (tab, held, seq, report) = match role {
        CallRole::Caller => (
            row.callee_tab.as_ref(),
            row.callee_hold,
            row.callee_hold_seq,
            &row.callee_caps,
        ),
        CallRole::Callee => (
            Some(&row.caller_tab),
            row.caller_hold,
            row.caller_hold_seq,
            &row.caller_caps,
        ),
    };
    let mut candidates: Vec<Value> = negotiations
        .iter()
        .filter_map(|n| {
            let stored = match role {
                CallRole::Caller => &n.callee_candidates,
                CallRole::Callee => &n.caller_candidates,
            };
            let stored = stored.as_array().filter(|stored| !stored.is_empty())?;
            let first = &stored[..stored.len().min(MAX_SNAPSHOT_CANDIDATES_PER_NEG)];
            Some(json!({ "negId": n.neg_id, "candidates": first }))
        })
        .collect();
    candidates.drain(..candidates.len().saturating_sub(MAX_SNAPSHOT_NEGOTIATIONS));
    let mut snapshot = json!({
        "v": row.protocol_version,
        "callId": row.id,
        "callState": row.state,
        "endReason": end_reason_for(row.end_reason, row.accepted_at.is_some(), role),
        "peerTabId": tab,
        "latestOffer": offer,
        "latestAnswer": answer,
        "peerHold": held.zip(seq).map(|(held, seq)| json!({ "held": held, "seq": seq })),
        "candidates": candidates,
    });
    set(&mut snapshot, "peerCapabilities", report.as_ref());
    parse_snapshot(&json::as_javascript(snapshot))
}

/// Null counts as absent.
fn set(object: &mut Value, key: &str, value: Option<&Value>) {
    if let Some(value) = value.filter(|value| !value.is_null()) {
        object[key] = value.clone();
    }
}

pub async fn snapshot_for(
    cx: &Cx,
    row: &CallSessionRow,
    role: CallRole,
) -> Result<ResyncSnapshot, Error> {
    let negotiations = match row.state {
        CallState::Ended => Vec::new(),
        _ => newest_negotiations(&cx.db, row.id).await?,
    };
    build_snapshot(row, role, negotiations).map_err(|error| {
        let call = row.id;
        Error::Other(format!("calls: no snapshot of call {call}: {error:?}"))
    })
}

async fn newest_negotiations(db: &Db, call: Uuid) -> Result<Vec<NegRow>, DbError> {
    let rows = sqlx::query_as(
        "SELECT neg_id, offer_sdp, offer_meta, answer_sdp, caller_candidates, callee_candidates
           FROM public.call_negotiation WHERE call_id = $1 ORDER BY neg_id DESC LIMIT $2",
    )
    .bind(call)
    .bind(NEGOTIATIONS)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// Why a call that went stale is over. One that was answered and never connected was never there to be lost.
fn stale_reason(state: CallState, capped: bool, unconnected: bool) -> CallEndReason {
    if state == CallState::Ringing {
        CallEndReason::Missed
    } else if capped {
        CallEndReason::CapReached
    } else if unconnected {
        CallEndReason::MediaFailed
    } else {
        CallEndReason::Lost
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SweepOptions {
    /// Calls were switched off: every live one ends, fresh or not.
    pub kill_all: bool,
    /// 200 without one, and always between 1 and 1,000.
    pub limit: Option<i64>,
    pub only_profile: Option<Uuid>,
    pub only_call: Option<Uuid>,
}

struct Stale {
    id: Uuid,
    reason: CallEndReason,
}

/// Ends the calls that hold nobody any more, oldest first, each in a transaction of its own.
///
/// # Errors
/// A call that cannot be ended goes to the log and is left to the next sweep. It is an error only when no call was ended: the others must
/// reach the caller, who takes back their relay logins.
pub async fn sweep_stale(cx: &Cx, options: SweepOptions) -> Result<Vec<Ended>, Error> {
    let kill_all = options.kill_all;
    let mut ended = Vec::new();
    let mut failed = None;
    for Stale { id, reason } in stale_calls(&cx.db, options).await? {
        let done = cx
            .db
            .transaction_with(TxOptions::limit(LIMIT), move |tx| {
                Box::pin(async move { end_stale(tx, id, reason, kill_all).await })
            })
            .await;
        match done {
            Ok(call) => ended.extend(call.map(|call| Ended { call, reason })),
            Err(error) => {
                tracing::error!(%error, call_id = %id, "calls.sweep");
                failed.get_or_insert(error);
            }
        }
    }
    match failed {
        Some(error) if ended.is_empty() => Err(error),
        _ => Ok(ended),
    }
}

async fn stale_calls(db: &Db, options: SweepOptions) -> Result<Vec<Stale>, DbError> {
    // The id comes last so that equal times have an order.
    let rows: Vec<PgRow> = sqlx::query(concat!(
        "SELECT id, state, COALESCE(connected_at <= now() - make_interval(secs => 7200), false) AS capped,
                COALESCE(state <> 'ringing' AND connected_at IS NULL AND accepted_at <= now() - make_interval(secs => 90), false)
                  AS unconnected
           FROM public.call_session
          WHERE state <> 'ended' AND ($1 OR NOT ",
        fresh!(),
        ") AND ($2::uuid IS NULL OR caller_id = $2::uuid OR callee_id = $2::uuid)
           AND ($3::uuid IS NULL OR id = $3::uuid)
         ORDER BY ringing_at, id
         LIMIT $4"
    ))
    .bind(options.kill_all)
    .bind(options.only_profile)
    .bind(options.only_call)
    .bind(options.limit.unwrap_or(200).clamp(1, 1000))
    .fetch_all(db)
    .await?;
    let stale = |row: &PgRow| {
        let state = word("state", row.try_get("state")?)?;
        let reason = stale_reason(state, row.try_get("capped")?, row.try_get("unconnected")?);
        Ok(Stale {
            id: row.try_get("id")?,
            reason: if options.kill_all {
                CallEndReason::KillSwitch
            } else {
                reason
            },
        })
    };
    rows.iter().map(stale).collect()
}

async fn end_stale(
    tx: &mut Tx<'_>,
    call: Uuid,
    reason: CallEndReason,
    kill_all: bool,
) -> Result<Option<EndedCallRow>, Error> {
    // It may have been heard from since the list was read.
    if !kill_all && !still_stale(tx, call).await? {
        return Ok(None);
    }
    end_call_in(tx, &any_live(call, reason)).await
}

async fn still_stale(tx: &mut Tx<'_>, call: Uuid) -> Result<bool, DbError> {
    let id: Option<Uuid> = sqlx::query_scalar(concat!(
        "SELECT id FROM public.call_session WHERE id = $1 AND state <> 'ended' AND NOT ",
        fresh!(),
        " FOR UPDATE"
    ))
    .bind(call)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(id.is_some())
}

fn any_live(call_id: Uuid, reason: CallEndReason) -> EndInput {
    EndInput {
        call_id,
        reason,
        from_states: None,
        profile_id: None,
    }
}

async fn end_each(
    tx: &mut Tx<'_>,
    calls: Vec<Uuid>,
    reason: CallEndReason,
) -> Result<Vec<EndedCallRow>, Error> {
    let mut ended = Vec::new();
    for call in calls {
        ended.extend(end_call_in(tx, &any_live(call, reason)).await?);
    }
    Ok(ended)
}

/// For a block between the two. A start that saw no block yet holds the same locks until it commits, and what it made is ended here.
pub async fn end_calls_between(
    cx: &Cx,
    a: Uuid,
    b: Uuid,
    reason: CallEndReason,
) -> Result<Vec<EndedCallRow>, Error> {
    cx.db
        .transaction_with(TxOptions::limit(LIMIT), move |tx| {
            Box::pin(async move {
                lock_people(tx, &[a, b]).await?;
                let live = sqlx::query_scalar(
                    "SELECT id FROM public.call_session
                      WHERE state <> 'ended' AND ((caller_id = $1 AND callee_id = $2) OR (caller_id = $2 AND callee_id = $1))",
                )
                .bind(a)
                .bind(b)
                .fetch_all(&mut **tx)
                .await
                .map_err(DbError::from)?;
                end_each(tx, live, reason).await
            })
        })
        .await
}

/// Every live call of one person, in the transaction that erases the account. A start at the same moment waits for that, or its call is
/// ended here.
pub async fn end_calls_of_in(
    tx: &mut Tx<'_>,
    person: Uuid,
    reason: CallEndReason,
) -> Result<Vec<EndedCallRow>, Error> {
    lock_people(tx, &[person]).await?;
    let live = sqlx::query_scalar(
        "SELECT id FROM public.call_session WHERE state <> 'ended' AND (caller_id = $1 OR callee_id = $1)",
    )
    .bind(person)
    .fetch_all(&mut **tx)
    .await
    .map_err(DbError::from)?;
    end_each(tx, live, reason).await
}

/// The newest call that rings this person now, for a page that may have missed the broadcast.
pub async fn ringing_call_for(cx: &Cx, person: Uuid) -> Result<Option<Uuid>, DbError> {
    let call = sqlx::query_scalar(concat!(
        "SELECT id FROM public.call_session WHERE callee_id = $1 AND state = 'ringing' AND ",
        fresh!(),
        " ORDER BY ringing_at DESC, id DESC LIMIT 1"
    ))
    .bind(person)
    .fetch_optional(&cx.db)
    .await?;
    Ok(call)
}

/// For a phone that never heard back from its start: it has no id to end the call by, and the start may still be on its way here. The mark
/// left behind stops one that comes later ([`StartResult::Abandoned`]); a call it has already made ends.
pub async fn abandon_start(
    cx: &Cx,
    conversation_id: &str,
    caller: Uuid,
    start_id: &str,
) -> Result<Vec<Ended>, Error> {
    let (conversation_id, start_id) = (conversation_id.to_owned(), start_id.to_owned());
    cx.db
        .transaction_with(TxOptions::limit(LIMIT), move |tx| {
            Box::pin(async move {
                lock_people(tx, &[caller]).await?;
                let mut ended = Vec::new();
                for (call, state) in give_up(tx, &conversation_id, caller, &start_id).await? {
                    let reason = match state.as_str() {
                        "ringing" => CallEndReason::Cancelled,
                        _ => CallEndReason::Hangup,
                    };
                    let call = end_call_in(tx, &any_live(call, reason)).await?;
                    ended.extend(call.map(|call| Ended { call, reason }));
                }
                Ok(ended)
            })
        })
        .await
}

/// Leaves the mark and lists the live calls of this start, with their states.
async fn give_up(
    tx: &mut Tx<'_>,
    conversation_id: &str,
    caller: Uuid,
    start_id: &str,
) -> Result<Vec<(Uuid, String)>, DbError> {
    sqlx::query(
        "INSERT INTO public.call_abandon (start_id) VALUES ($1) ON CONFLICT (start_id) DO NOTHING",
    )
    .bind(start_id)
    .execute(&mut **tx)
    .await?;
    let live = sqlx::query_as(
        "SELECT id, state FROM public.call_session
          WHERE conversation_id = $1 AND caller_id = $2 AND start_id = $3 AND state <> 'ended'",
    )
    .bind(conversation_id)
    .bind(caller)
    .bind(start_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(live)
}

/// By the clock of the database, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallClock {
    /// Never below 0.
    pub ring_remaining_ms: i64,
    /// Of the two hours. `None` before it connected; below 0 when they are over.
    pub cap_remaining_ms: Option<i64>,
    pub ended_ago_ms: Option<i64>,
}

pub async fn call_clock(cx: &Cx, call: Uuid) -> Result<Option<CallClock>, DbError> {
    let clock: Option<(f64, Option<f64>, Option<f64>)> = sqlx::query_as(
        "SELECT GREATEST(0, EXTRACT(EPOCH FROM (ringing_at + make_interval(secs => 45) - now())) * 1000)::float8,
                (EXTRACT(EPOCH FROM (connected_at + make_interval(secs => 7200) - now())) * 1000)::float8,
                (EXTRACT(EPOCH FROM (now() - ended_at)) * 1000)::float8
           FROM public.call_session WHERE id = $1",
    )
    .bind(call)
    .fetch_optional(&cx.db)
    .await?;
    let whole = |ms: f64| number::round(ms) as i64;
    Ok(clock.map(|(ring, cap, ended)| CallClock {
        ring_remaining_ms: whole(ring),
        cap_remaining_ms: cap.map(whole),
        ended_ago_ms: ended.map(whole),
    }))
}

/// What the limits on calls count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairCallCounts {
    /// Calls of this caller to this person in 24 hours that ended without a connection, those to a busy person included.
    pub unanswered: i32,
    /// How many different people called this person in the last hour.
    pub inbound: i32,
    /// How often this caller did in that hour.
    pub known: i32,
}

pub async fn pair_call_counts(
    cx: &Cx,
    caller: Uuid,
    callee: Uuid,
) -> Result<PairCallCounts, DbError> {
    let (unanswered, inbound, known) = sqlx::query_as(
        "SELECT (SELECT count(*)::int FROM public.call_session
                  WHERE caller_id = $1 AND callee_id = $2 AND state = 'ended'
                    AND connected_at IS NULL AND ringing_at > now() - interval '24 hours'),
                (SELECT count(DISTINCT caller_id)::int FROM public.call_session
                  WHERE callee_id = $2 AND ringing_at > now() - interval '1 hour'),
                (SELECT count(*)::int FROM public.call_session
                  WHERE caller_id = $1 AND callee_id = $2 AND ringing_at > now() - interval '1 hour')",
    )
    .bind(caller)
    .bind(callee)
    .fetch_one(&cx.db)
    .await?;
    Ok(PairCallCounts {
        unanswered,
        inbound,
        known,
    })
}

/// Every run of the sweep leaves its time. Calls cannot be switched on without a recent one ([`sweep_is_fresh`]).
pub async fn stamp_sweep(cx: &Cx) -> Result<(), DbError> {
    let stamp = "INSERT INTO public.call_config (id, swept_at) VALUES (1, now()) ON CONFLICT (id) DO UPDATE SET swept_at = now()";
    write(&cx.db, stamp).await?;
    Ok(())
}

/// Whether the sweep ran in the last [`SWEEP_FRESH_S`] seconds. `false` too while the table or its column is missing.
pub async fn sweep_is_fresh(cx: &Cx) -> Result<bool, DbError> {
    let fresh: Result<Option<Option<bool>>, _> = sqlx::query_scalar(
        "SELECT swept_at > now() - make_interval(secs => $1::bigint) FROM public.call_config WHERE id = 1",
    )
    .bind(SWEEP_FRESH_S)
    .fetch_optional(&cx.db)
    .await;
    match fresh.map_err(DbError::from) {
        Ok(fresh) => Ok(fresh.flatten() == Some(true)),
        Err(error) if matches!(error.sqlstate().as_deref(), Some("42P01" | "42703")) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Deletes the numbers about calls that are older than 90 days, and says how many. The calls themselves stay: how long, the law decides.
///
/// The marks of [`abandon_start`] go after ten minutes, long after any start they could stop. If that fails, the rest still happens.
pub async fn purge_old_telemetry(cx: &Cx) -> Result<u64, DbError> {
    let marks =
        "DELETE FROM public.call_abandon WHERE created_at < now() - make_interval(mins => 10)";
    if let Err(error) = write(&cx.db, marks).await {
        tracing::error!(%error, "calls.purgeAbandons");
    }
    let telemetry =
        "DELETE FROM public.call_telemetry WHERE created_at < now() - make_interval(days => 90)";
    write(&cx.db, telemetry).await
}

/// How many rows it wrote.
async fn write(db: &Db, sql: &'static str) -> Result<u64, DbError> {
    let writer = db.clone();
    db.run_to_end(async move {
        let done = sqlx::query(sql).execute(writer.one_write()).await?;
        Ok(done.rows_affected())
    })
    .await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "server_session_tests.rs"]
mod tests;
