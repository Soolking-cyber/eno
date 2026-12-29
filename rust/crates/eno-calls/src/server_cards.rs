//! `src/lib/calls/server/cards.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.
//!
//! What a call leaves behind: a line in the thread, a bell, and what the lock screen shows. The texts are stored in both languages.
//!
//! ⛔ Busy, declined, cancelled and not answered are all "missed call" in the thread. Both people read it, so any other word would tell the
//! caller what the server never says.
//!
//! All of it happens after the change is saved and must not undo it: what fails is logged. One writer for each call, because only the
//! transaction that ended it got the row.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::calls_card_text::{
    CALL_DONE_LINE, CALL_FAILED_LINE, CALL_MISSED_LINE, CALL_REQUEST_TEXT, MISSED_TEXT, RING_TEXT,
};
use eno_base::calls_types::{CallEndReason, CallMedia, CallState, RING_TIMEOUT_S};
use eno_base::chat_lines::halves_of;
use eno_base::utils::mask_email_handle;
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, cuid, sqlx};
use eno_messages::messages::{ConvoForSend, PlainKind, SendError, SendOpts, insert_message};
#[cfg(not(test))]
use eno_trust::push::send_push_to_profile;
use eno_trust::push::{PushDelivery, PushInput, PushText, Urgency};
use js_compat::base64;
use sha2::{Digest, Sha256};
#[cfg(test)]
use tests::send_push_to_profile;
use uuid::Uuid;

use crate::server_session::{CallSessionRow, EndedCallRow, load_call};

/// The call that rings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RingRow {
    pub id: Uuid,
    pub conversation_id: String,
    pub caller_id: Option<Uuid>,
    pub callee_id: Option<Uuid>,
    pub media: CallMedia,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Completed,
    Missed,
    Failed,
}

/// `connected` and `state` as they were when it ended.
fn outcome_of(connected: bool, state: CallState, reason: CallEndReason) -> Outcome {
    use CallEndReason::{Cancelled, Declined, Missed, Unavailable};
    if connected {
        Outcome::Completed
    } else if matches!(state, CallState::Ringing | CallState::Ended)
        || matches!(reason, Missed | Declined | Unavailable | Cancelled)
    {
        Outcome::Missed
    } else {
        Outcome::Failed
    }
}

/// 0:42, 3:12, 1:02:03. Never negative.
fn duration(secs: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    // It is whole and not negative.
    let secs = if secs.is_finite() {
        secs.max(0.0) as u64
    } else {
        0
    };
    let (hours, minutes, secs) = (secs / 3600, secs % 3600 / 60, secs % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}

/// The line in the thread. It never says "video": whether a camera was on, nobody knows here.
fn card_text(outcome: Outcome, secs: f64) -> String {
    match outcome {
        Outcome::Completed => format!("{CALL_DONE_LINE} · {}", duration(secs)),
        Outcome::Missed => CALL_MISSED_LINE.to_owned(),
        Outcome::Failed => CALL_FAILED_LINE.to_owned(),
    }
}

/// Every notice of one call has it, so that on the phone the next one takes the place of the last.
fn tag(call: Uuid) -> String {
    format!("call-{call}")
}

/// The same for a phone that is offline: at the push service a newer notice takes the place of one that still waits there. A topic may have
/// 32 characters and an id has 36.
fn topic(call: Uuid) -> String {
    let mut topic = base64::encode_url(&Sha256::digest(format!("eno-call:{call}")));
    topic.truncate(32);
    topic
}

async fn display_name(db: &Db, person: Uuid) -> Result<String, DbError> {
    let profile: Option<(Option<String>, Option<String>)> =
        sqlx::query_as(r#"SELECT "displayName", email FROM "Profile" WHERE id = $1"#)
            .bind(person)
            .fetch_optional(db)
            .await?;
    let (name, email) = profile.unwrap_or_default();
    Ok(name
        .filter(|name| !name.is_empty())
        .or_else(|| mask_email_handle(email.as_deref()))
        .unwrap_or_else(|| "eno".to_owned()))
}

async fn thread(db: &Db, conversation: &str) -> Result<Option<ConvoForSend>, DbError> {
    let row: Option<(String, Uuid, Option<Uuid>, Option<String>)> = sqlx::query_as(
        r#"SELECT id, "buyerProfileId", "sellerProfileId", "listingId" FROM "Conversation" WHERE id = $1"#,
    )
    .bind(conversation)
    .fetch_optional(db)
    .await?;
    let convo = |(id, buyer_profile_id, seller_profile_id, listing_id)| ConvoForSend {
        id,
        buyer_profile_id,
        seller_profile_id,
        listing_id,
        visa_application_id: None,
    };
    Ok(row.map(convo))
}

async fn say(
    cx: &Cx,
    convo: &ConvoForSend,
    from: Uuid,
    text: &str,
    kind: PlainKind,
) -> Result<(), Error> {
    let opts = SendOpts {
        kind,
        ..SendOpts::default()
    };
    match insert_message(cx, convo, from, text, opts).await {
        Ok(_) => Ok(()),
        Err(SendError::Db(error)) => Err(error.into()),
        Err(error) => Err(Error::Other(error.to_string())),
    }
}

async fn bell(
    db: &Db,
    to: Uuid,
    kind: &str,
    from: &str,
    text: &str,
    conversation: &str,
) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "Notification" ("id", "recipientId", "type", "title", "body", "actorName", "conversationId", "read", "createdAt")
           VALUES ($1, $2, $3, $4, $5, $4, $6, false, $7)"#,
    )
    .bind(cuid())
    .bind(to)
    .bind(kind)
    .bind(from)
    .bind(text)
    .bind(conversation)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(())
}

fn both(text: &str) -> PushText {
    let (vi, en) = halves_of(text);
    PushText::Pair { vi, en }
}

fn notice(title: String, text: &str, url: String, tag: String) -> PushInput {
    PushInput {
        title: PushText::Plain(title),
        body: Some(both(text)),
        url: Some(url),
        tag: Some(tag),
        badge: None,
        silent: None,
        ring: None,
    }
}

/// Rings every device of the person who is called, also those that have the app open: a browser wants something shown for every push. Every
/// end of the ringing replaces this notice, or a lock screen would go on saying "Incoming call".
pub async fn send_ring_push(app: &Cx, row: RingRow) {
    if let Err(error) = ring(app, &row).await {
        tracing::error!(%error, op = "calls.ringPush", call_id = %row.id);
    }
}

async fn ring(cx: &Cx, row: &RingRow) -> Result<(), DbError> {
    let (Some(caller), Some(callee)) = (row.caller_id, row.callee_id) else {
        return Ok(());
    };
    // This runs after the answer to the caller. A call that ended since must not ring after its replacement was sent.
    let now = load_call(cx, row.id).await?;
    if now.is_none_or(|now| now.state != CallState::Ringing) {
        return Ok(());
    }
    let input = PushInput {
        ring: Some(true),
        ..notice(
            display_name(&cx.db, caller).await?,
            RING_TEXT,
            format!("/messages/{}?call={}", row.conversation_id, row.id),
            tag(row.id),
        )
    };
    let delivery = PushDelivery {
        urgency: Some(Urgency::High),
        ttl_sec: Some(RING_TIMEOUT_S),
        topic: Some(topic(row.id)),
        skip_badge: true,
    };
    send_push_to_profile(cx, callee, input, &delivery).await?;
    Ok(())
}

/// Replaces the ringing notice where no "missed call" will: answered, declined, blocked, switched off. Silent, because a notice that says
/// "it is over" must not buzz. `named`: with the caller's name as the title, else "eno".
pub async fn replace_ring_push(app: &Cx, row: &CallSessionRow, body: &str, named: bool) {
    if let Err(error) = replace(app, row, body, named).await {
        tracing::error!(%error, op = "calls.replaceRingPush", call_id = %row.id);
    }
}

async fn replace(cx: &Cx, row: &CallSessionRow, body: &str, named: bool) -> Result<(), DbError> {
    let Some(callee) = row.callee_id else {
        return Ok(());
    };
    let title = match row.caller_id.filter(|_| named) {
        Some(caller) => display_name(&cx.db, caller).await?,
        None => "eno".to_owned(),
    };
    let url = format!("/messages/{}", row.conversation_id);
    let mut input = PushInput {
        silent: Some(true),
        ..notice(title, body, url, tag(row.id))
    };
    if !body.contains(" · ") {
        input.body = Some(PushText::Plain(body.to_owned()));
    }
    let delivery = PushDelivery {
        urgency: Some(Urgency::High),
        ttl_sec: Some(3600),
        topic: Some(topic(row.id)),
        skip_badge: true,
    };
    send_push_to_profile(cx, callee, input, &delivery).await?;
    Ok(())
}

/// The line in the thread, from the caller. If the call was missed, a bell and a push too: `true` says that the push replaced the ringing.
pub(crate) async fn write_call_record(
    cx: &Cx,
    before: &EndedCallRow,
    reason: CallEndReason,
) -> bool {
    record(cx, before, reason).await.unwrap_or_else(|error| {
        tracing::error!(%error, op = "calls.writeCallRecord", call_id = %before.row.id);
        false
    })
}

async fn record(cx: &Cx, before: &EndedCallRow, reason: CallEndReason) -> Result<bool, Error> {
    let row = &before.row;
    // Of an erased account nobody can be told.
    let (Some(caller), Some(callee)) = (row.caller_id, row.callee_id) else {
        return Ok(false);
    };
    // ⛔ A blocked call leaves nothing: no line, bell or push from the person who has just been blocked.
    if reason == CallEndReason::Blocked {
        return Ok(false);
    }
    let Some(convo) = thread(&cx.db, &row.conversation_id).await? else {
        return Ok(false);
    };
    let connected = row.connected_at.is_some();
    let outcome = outcome_of(connected, row.state, reason);
    let secs = before.connected_secs.filter(|_| connected).unwrap_or(0.0);
    say(
        cx,
        &convo,
        caller,
        &card_text(outcome, secs),
        PlainKind::Call,
    )
    .await?;
    // Who declined knows it, and the switch ends everybody's ringing at once.
    let quiet = matches!(reason, CallEndReason::Declined | CallEndReason::KillSwitch);
    if outcome != Outcome::Missed || quiet {
        return Ok(false);
    }
    let name = display_name(&cx.db, caller).await?;
    let conversation = &row.conversation_id;
    bell(
        &cx.db,
        callee,
        "call_missed",
        &name,
        MISSED_TEXT,
        conversation,
    )
    .await?;
    let url = format!("/messages/{conversation}");
    let delivery = PushDelivery {
        urgency: Some(Urgency::High),
        topic: Some(topic(row.id)),
        ..PushDelivery::default()
    };
    let input = notice(name, MISSED_TEXT, url, tag(row.id));
    send_push_to_profile(cx, callee, input, &delivery).await?;
    Ok(true)
}

/// "… would like to call you", with the button that allows it, a bell and a push. `false`: the thread is gone and nothing was written.
///
/// Goes on to its end when the visitor leaves.
///
/// # Errors
/// Nothing was written. A bell or push that fails is no error.
pub async fn write_call_request(
    cx: &Cx,
    conversation_id: &str,
    requester_id: Uuid,
    recipient_id: Uuid,
) -> Result<bool, Error> {
    let (own, conversation) = (cx.clone(), conversation_id.to_owned());
    let work = async move {
        let Some(convo) = thread(&own.db, &conversation).await? else {
            return Ok(false);
        };
        let kind = PlainKind::CallRequest;
        say(&own, &convo, requester_id, CALL_REQUEST_TEXT, kind).await?;
        if let Err(error) = announce(&own, &conversation, requester_id, recipient_id).await {
            tracing::error!(%error, op = "calls.writeCallRequest", conversation_id = conversation);
        }
        Ok(true)
    };
    cx.db.run_to_end(work).await
}

async fn announce(cx: &Cx, conversation: &str, from: Uuid, to: Uuid) -> Result<(), DbError> {
    let name = display_name(&cx.db, from).await?;
    // Shorter than the 140 characters a bell shows.
    bell(
        &cx.db,
        to,
        "call_request",
        &name,
        CALL_REQUEST_TEXT,
        conversation,
    )
    .await?;
    let url = format!("/messages/{conversation}");
    let input = notice(
        name,
        CALL_REQUEST_TEXT,
        url,
        format!("convo-{conversation}"),
    );
    send_push_to_profile(cx, to, input, &PushDelivery::default()).await?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "server_cards_tests.rs"]
pub(crate) mod tests;
