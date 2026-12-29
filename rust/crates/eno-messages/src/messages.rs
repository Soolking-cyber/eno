//! `src/lib/messages.ts`: the one place where a message is written, and the one where a row becomes what a reader gets.
//!
//! Every INSERT into "Message" goes through here, together with the thread's preview and unread counter. A trigger on the table tells the
//! open pages. A text rings no bell, because the thread's own counter shows it; an offer does.
//!
//! ⛔ A message its sender took back keeps its text in the row. [`serialize_message`] is the only way out.
//!
//! The answers hold numbers as JavaScript does: write them with `js_compat::json::stringify`, or an amount ends in ".0".
#![warn(unused, clippy::all, clippy::todo)]

use std::cmp::Ordering;
use std::fmt;
use std::sync::LazyLock;
use std::time::Duration;

use eno_base::admin_macros::{Locale2, pick_locale};
use eno_base::chat_lines::localize_line_head;
use eno_base::feed_text::cut_text;
use eno_base::guides_registry::Lang;
use eno_base::offer_lines::{
    OFFER_ACCEPTED_LINE, OFFER_DECLINED_LINE, OFFER_MADE_LINE, localize_offer_line,
};
use eno_base::partner_welcome_line::{PARTNER_BUY_LINE, PARTNER_WELCOME_LINES};
use eno_base::service_deal::{
    DEAL_WITHDRAWN_LINE, DealKind, deal_confirmed_line, deal_requested_line,
};
use eno_base::trips_itinerary_wizard::TRIP_WIZARD_STEPS;
use eno_base::utils::mask_email_handle;
use eno_base::visa_reference::normalize_visa_reference;
use eno_base::visa_schema::VisaPayload;
use eno_base::vnd::{MoneyLocale, format_money_full, money_locale};
use eno_core::cx::Cx;
use eno_core::trips_status::TRIP_TRANSITIONS;
use eno_db::{BoxFuture, Db, DbError, DbTime, LockKey, Tx, TxOptions, cuid, float15};
use eno_listings::rental_check_shared::{
    AvailabilityRequestItem, AvailabilityRequestMeta, Origin, RENTAL_CHECK_MAX_ITEMS,
    RENTAL_CHECK_MAX_REQUIREMENTS, RentalCheckChannel, RentalContact, is_rental_check_id,
    is_rental_check_request_id,
};
use eno_trust::push::{PushDelivery, PushInput, PushText, send_push_to_profile};
use js_compat::order::{Collation, LocaleOrder, compare_utf16};
use js_compat::text::{is_space, utf16_len};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::PgConnection;
use uuid::Uuid;

/// UTF-16 units of the preview in the inbox, and of an offer's bell and push.
const PREVIEW: f64 = 140.0;
/// UTF-16 units of a quoted message.
const QUOTE: f64 = 160.0;
/// UTF-16 units of a stored card.
const MAX_META_JSON: usize = 4096;
/// Names the AI flagged on one step card.
const MAX_NEEDS_REVIEW: usize = 80;
const PUSH_LIMIT: Duration = Duration::from_secs(15);

// ---- The cards: what "metaJson" may hold. No visa answer and no price of a trip is ever in one.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepState {
    Active,
    Done,
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PickerState {
    Active,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckoutStatus {
    Unpaid,
    Paid,
    Failed,
}

/// What a payment provider can say about a checkout card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckoutStamp {
    Paid,
    Failed,
}

/// One step of the visa form in the thread.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisaStepMeta {
    /// Always 1, here and in the other cards.
    pub v: u8,
    /// 1 to 5.
    pub step: u8,
    pub application_id: String,
    pub state: StepState,
    /// Names of fields a person must look at, never their values.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_review: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisaCheckoutMeta {
    pub v: u8,
    pub application_id: String,
    pub amount_usd: f64,
    pub status: CheckoutStatus,
}

/// The finished visa. It names a document and gives nobody a right to read it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisaResultMeta {
    pub v: u8,
    pub application_id: String,
    pub document_id: String,
    /// `EV-1042`, in that form only: it goes into a file name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
}

/// The choice of a visa product. The products and prices are read when it is drawn.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisaPickerMeta {
    pub v: u8,
    pub application_id: String,
    pub state: PickerState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_listing_id: Option<String>,
}

/// A quote of the trip desk, or a traveller's wish to book. Amounts and status are read from the case when it is drawn.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TripCaseMeta {
    pub v: u8,
    pub request_id: String,
}

/// A case has moved. The status stands in the card, because it says what was true then.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TripStatusMeta {
    pub v: u8,
    pub request_id: String,
    pub status: String,
}

/// One step of the trip planner in the thread. No case exists yet, and none of the traveller's answers is here.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TripStepMeta {
    pub v: u8,
    pub step: u8,
    pub state: PickerState,
    /// On the last card only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub itinerary_id: Option<String>,
}

/// Each kind with its card.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum MessageMeta {
    VisaStep(VisaStepMeta),
    VisaCheckout(VisaCheckoutMeta),
    VisaResult(VisaResultMeta),
    VisaPicker(VisaPickerMeta),
    TripQuote(TripCaseMeta),
    TripStatus(TripStatusMeta),
    TripStep(TripStepMeta),
    TripRequest(TripCaseMeta),
    /// Of a feature that is gone: read, never written.
    Availability(AvailabilityRequestMeta),
}

/// A visa card to send.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum VisaMeta {
    Step(VisaStepMeta),
    Checkout(VisaCheckoutMeta),
    Result(VisaResultMeta),
    Picker(VisaPickerMeta),
}

impl VisaMeta {
    const fn kind(&self) -> &'static str {
        match self {
            Self::Step(_) => "visa_step",
            Self::Checkout(_) => "visa_checkout",
            Self::Result(_) => "visa_result",
            Self::Picker(_) => "visa_picker",
        }
    }

    fn application_id(&self) -> &str {
        match self {
            Self::Step(card) => &card.application_id,
            Self::Checkout(card) => &card.application_id,
            Self::Result(card) => &card.application_id,
            Self::Picker(card) => &card.application_id,
        }
    }
}

/// A trip card to send. The traveller writes `Request`, the desk all others.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum TripMeta {
    Quote(TripCaseMeta),
    Status(TripStatusMeta),
    Step(TripStepMeta),
    Request(TripCaseMeta),
}

impl TripMeta {
    const fn kind(&self) -> &'static str {
        match self {
            Self::Quote(_) => "trip_quote",
            Self::Status(_) => "trip_status",
            Self::Step(_) => "trip_step",
            Self::Request(_) => "trip_request",
        }
    }

    /// The case the card is about, and the status that case must have when the card is written.
    fn case(&self) -> Option<(&str, Option<&str>)> {
        match self {
            Self::Quote(card) | Self::Request(card) => Some((&card.request_id, None)),
            Self::Status(card) => Some((&card.request_id, Some(&card.status))),
            Self::Step(_) => None,
        }
    }
}

/// The kinds with a card.
#[must_use]
pub fn is_card_kind(k: &str) -> bool {
    matches!(
        k,
        "visa_step"
            | "visa_checkout"
            | "visa_result"
            | "visa_picker"
            | "trip_quote"
            | "trip_status"
            | "trip_step"
            | "trip_request"
            | "availability_request"
    )
}

/// The only words [`VisaStepMeta::needs_review`] may hold.
#[must_use]
pub fn is_visa_payload_field_name(n: &str) -> bool {
    VisaPayload::FIELDS.contains(&n)
}

/// A stored card, or `None` for another kind, broken JSON, an unknown version and everything that is not exactly the card.
#[must_use]
pub fn parse_message_meta(kind: &str, meta_json: Option<&str>) -> Option<MessageMeta> {
    let text = meta_json.filter(|_| is_card_kind(kind))?;
    let mut card = Fields::of(js_compat::json::parse(text).ok()?)?;
    if card.number("v")? != 1.0 {
        return None;
    }
    let meta = match kind {
        "visa_step" => MessageMeta::VisaStep(VisaStepMeta {
            v: 1,
            step: card.step(&[1, 2, 3, 4, 5])?,
            application_id: card.text("applicationId", is_uuid)?,
            state: card.word("state")?,
            needs_review: card.optional("needsReview", field_names)?,
        }),
        "visa_checkout" => MessageMeta::VisaCheckout(VisaCheckoutMeta {
            v: 1,
            application_id: card.text("applicationId", is_uuid)?,
            amount_usd: card.number("amountUsd").filter(|n| is_fee(*n))?,
            status: card.word("status")?,
        }),
        "visa_result" => MessageMeta::VisaResult(VisaResultMeta {
            v: 1,
            application_id: card.text("applicationId", is_uuid)?,
            document_id: card.text("documentId", is_uuid)?,
            reference: card.optional("reference", |v| {
                text_of(v, |s| {
                    normalize_visa_reference(Some(s)).as_deref() == Some(s)
                })
            })?,
        }),
        "visa_picker" => MessageMeta::VisaPicker(VisaPickerMeta {
            v: 1,
            application_id: card.text("applicationId", is_uuid)?,
            state: card.word("state")?,
            selected_listing_id: card
                .optional("selectedListingId", |v| text_of(v, is_rental_check_id))?,
        }),
        "trip_quote" => MessageMeta::TripQuote(TripCaseMeta {
            v: 1,
            request_id: card.text("requestId", is_rental_check_id)?,
        }),
        "trip_request" => MessageMeta::TripRequest(TripCaseMeta {
            v: 1,
            request_id: card.text("requestId", is_rental_check_id)?,
        }),
        "trip_status" => MessageMeta::TripStatus(TripStatusMeta {
            v: 1,
            request_id: card.text("requestId", is_rental_check_id)?,
            status: card.text("status", |s| {
                TRIP_TRANSITIONS.iter().any(|(status, _)| *status == s)
            })?,
        }),
        "trip_step" => MessageMeta::TripStep(TripStepMeta {
            v: 1,
            step: card.step(&TRIP_WIZARD_STEPS)?,
            state: card.word("state")?,
            itinerary_id: card.optional("itineraryId", |v| text_of(v, is_rental_check_id))?,
        }),
        _ => MessageMeta::Availability(availability(&mut card)?),
    };
    card.end().then_some(meta)
}

fn availability(card: &mut Fields) -> Option<AvailabilityRequestMeta> {
    let Value::Array(stored) = card.take("items")? else {
        return None;
    };
    if stored.is_empty() || stored.len() > RENTAL_CHECK_MAX_ITEMS {
        return None;
    }
    let items = stored
        .into_iter()
        .map(rental_item)
        .collect::<Option<Vec<_>>>()?;
    let twice = |(at, item): (usize, &AvailabilityRequestItem)| {
        items.iter().take(at).any(|other| other.id == item.id)
    };
    if items.iter().enumerate().any(twice) {
        return None;
    }
    let mut contact = Fields::of(card.take("contact")?)?;
    let (channel, looks_right): (_, fn(&str) -> bool) =
        match contact.text("channel", |_| true)?.as_str() {
            "zalo" => (RentalCheckChannel::Zalo, |s| {
                s.len() == 11 && s.starts_with("84") && is_digits(s)
            }),
            "whatsapp" => (RentalCheckChannel::Whatsapp, |s| {
                (8..=15).contains(&s.len()) && is_digits(s)
            }),
            "email" => (RentalCheckChannel::Email, is_plain_email),
            _ => return None,
        };
    let value = contact.text("value", |s| at_most(s, 254) && looks_right(s))?;
    contact.end().then_some(())?;
    Some(AvailabilityRequestMeta {
        v: 1,
        request_id: card.text("requestId", is_rental_check_request_id)?,
        items,
        requirements: card.text("requirements", |s| {
            at_most(s, RENTAL_CHECK_MAX_REQUIREMENTS)
        })?,
        contact: RentalContact { channel, value },
        origin: match card.text("origin", |_| true)?.as_str() {
            "vn" => Origin::Vn,
            "forum" => Origin::Forum,
            _ => return None,
        },
        lang: match card.text("lang", |_| true)?.as_str() {
            "en" => Lang::En,
            "vi" => Lang::Vi,
            _ => return None,
        },
    })
}

fn rental_item(stored: Value) -> Option<AvailabilityRequestItem> {
    let mut item = Fields::of(stored)?;
    let read = AvailabilityRequestItem {
        id: item.text("id", is_rental_check_id)?,
        title: item.text("title", |s| at_most(s, 140))?,
        title_vi: item.nullable_text("titleVi", |s| at_most(s, 140))?,
        image: item.nullable_text("image", |s| at_most(s, 512) && is_picture_address(s))?,
        price: item.number("price").filter(|n| (0.0..=1e13).contains(n))?,
        currency: item.text("currency", |s| {
            s == "₫" || (s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()))
        })?,
        price_unit: item.text("priceUnit", |s| at_most(s, 32))?,
    };
    item.end().then_some(read)
}

/// An object whose every key must be asked for: zod's `.strict()`.
struct Fields(Map<String, Value>);

impl Fields {
    fn of(value: Value) -> Option<Self> {
        match value {
            Value::Object(map) => Some(Self(map)),
            _ => None,
        }
    }

    fn take(&mut self, key: &str) -> Option<Value> {
        self.0.swap_remove(key)
    }

    /// The outer `None` is a refusal, also for `null`.
    #[allow(clippy::option_option)]
    fn optional<T>(
        &mut self,
        key: &str,
        read: impl FnOnce(Value) -> Option<T>,
    ) -> Option<Option<T>> {
        match self.take(key) {
            None => Some(None),
            Some(value) => read(value).map(Some),
        }
    }

    fn text(&mut self, key: &str, fits: impl FnOnce(&str) -> bool) -> Option<String> {
        text_of(self.take(key)?, fits)
    }

    #[allow(clippy::option_option)]
    fn nullable_text(
        &mut self,
        key: &str,
        fits: impl FnOnce(&str) -> bool,
    ) -> Option<Option<String>> {
        match self.take(key)? {
            Value::Null => Some(None),
            value => text_of(value, fits).map(Some),
        }
    }

    fn number(&mut self, key: &str) -> Option<f64> {
        self.take(key)?.as_f64()
    }

    fn step(&mut self, steps: &[u8]) -> Option<u8> {
        let step = self.number("step")?;
        steps.iter().copied().find(|n| f64::from(*n) == step)
    }

    /// One of the names of a plain enum. Only text: serde would also take `{"active":null}`.
    fn word<T: DeserializeOwned>(&mut self, key: &str) -> Option<T> {
        let word = self.text(key, |_| true)?;
        serde_json::from_value(Value::String(word)).ok()
    }

    fn end(&self) -> bool {
        self.0.is_empty()
    }
}

fn text_of(value: Value, fits: impl FnOnce(&str) -> bool) -> Option<String> {
    match value {
        Value::String(text) if fits(&text) => Some(text),
        _ => None,
    }
}

fn field_names(value: Value) -> Option<Vec<String>> {
    match value {
        Value::Array(names) if names.len() <= MAX_NEEDS_REVIEW => names
            .into_iter()
            .map(|name| text_of(name, is_visa_payload_field_name))
            .collect(),
        _ => None,
    }
}

/// zod counts characters, not UTF-16 units.
fn at_most(s: &str, max: usize) -> bool {
    s.chars().nth(max).is_none()
}

fn is_digits(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_digit())
}

/// Hyphens at the usual places, any version, small or large letters.
fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(at, b)| {
            if matches!(at, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

/// 0 to 10,000 in whole cents. zod's own remainder, with its tolerance: 0.07 is not a multiple of 0.01 for `%`.
fn is_fee(n: f64) -> bool {
    let ratio = n / 0.01;
    let tolerance = 4.0 * f64::EPSILON * ratio.abs().max(1.0);
    (0.0..=10_000.0).contains(&n) && (ratio - js_compat::number::round(ratio)).abs() < tolerance
}

/// `https://…` or a path of this site, never `//another-site`.
fn is_picture_address(s: &str) -> bool {
    let rest = s.strip_prefix("https://").or_else(|| {
        s.strip_prefix('/')
            .filter(|rest| !rest.starts_with(['/', '\\']))
    });
    rest.is_some_and(|rest| !rest.contains(|c| is_space(c) || c == '\\'))
}

/// One `@`, a dot in the domain, and no sign that means something in an address of a page.
fn is_plain_email(s: &str) -> bool {
    let odd = |c| is_space(c) || "?#&<>\"'\\/,;:()[]%".contains(c);
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    // The first dot that has something before it leaves the most after it.
    let end = domain
        .char_indices()
        .skip(1)
        .find(|(_, c)| *c == '.')
        .and_then(|(dot, _)| domain.get(dot + 1..));
    !local.is_empty()
        && !s.contains(odd)
        && !domain.contains('@')
        && end.is_some_and(|end| utf16_len(end) >= 2)
}

// ---- Reading.

#[derive(Clone, Debug)]
pub struct ReactionRow {
    pub emoji: String,
    pub profile_id: Uuid,
}

/// The message another one answers, as it is now: once it is taken back, no quote shows it.
#[derive(Clone, Debug)]
pub struct QuotedRow {
    pub id: String,
    pub body: String,
    pub sender_profile_id: Uuid,
    pub deleted_at: Option<DbTime>,
}

/// What [`serialize_message`] needs. [`newest_messages`] reads it.
#[derive(Clone, Debug)]
pub struct MessageRow {
    pub id: String,
    pub sender_profile_id: Uuid,
    pub body: String,
    pub created_at: DbTime,
    /// Free text: a word nobody knows is passed on.
    pub kind: String,
    pub offer_amount: Option<f64>,
    pub offer_status: Option<String>,
    pub meta_json: Option<String>,
    pub deleted_at: Option<DbTime>,
    pub reactions: Vec<ReactionRow>,
    pub reply_to: Option<QuotedRow>,
}

/// One emoji on one message, as the reader sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedReaction {
    pub emoji: String,
    pub count: u32,
    pub mine: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedReplyTo {
    pub id: String,
    pub body: String,
    pub mine: bool,
    pub deleted: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedMessage {
    pub id: String,
    pub mine: bool,
    pub body: String,
    pub created_at: String,
    pub kind: String,
    pub offer_amount: Option<f64>,
    pub offer_status: Option<String>,
    pub meta: Option<MessageMeta>,
    pub reactions: Vec<SerializedReaction>,
    pub deleted: bool,
    pub reply_to: Option<SerializedReplyTo>,
}

/// What `viewer` gets of a message. One that was taken back keeps its kind, its time and its quote, and nothing else.
#[must_use]
pub fn serialize_message(row: &MessageRow, viewer: Uuid) -> SerializedMessage {
    let shown = row.deleted_at.is_none();
    SerializedMessage {
        id: row.id.clone(),
        mine: row.sender_profile_id == viewer,
        body: if shown {
            row.body.clone()
        } else {
            String::new()
        },
        created_at: row.created_at.to_string(),
        kind: row.kind.clone(),
        offer_amount: row.offer_amount.filter(|_| shown).map(float15),
        offer_status: row.offer_status.clone().filter(|_| shown),
        meta: row
            .meta_json
            .as_deref()
            .filter(|_| shown)
            .and_then(|json| parse_message_meta(&row.kind, Some(json))),
        reactions: if shown {
            fold_reactions(&row.reactions, viewer)
        } else {
            Vec::new()
        },
        deleted: !shown,
        reply_to: row.reply_to.as_ref().map(|quoted| quote(quoted, viewer)),
    }
}

fn quote(quoted: &QuotedRow, viewer: Uuid) -> SerializedReplyTo {
    let deleted = quoted.deleted_at.is_some();
    SerializedReplyTo {
        id: quoted.id.clone(),
        body: if deleted {
            String::new()
        } else {
            cut_text(&quoted.body, QUOTE)
        },
        mine: quoted.sender_profile_id == viewer,
        deleted,
    }
}

/// The most used first, then by the sign itself, so that equal ones never change places. Who reacted is not in it.
#[must_use]
pub fn fold_reactions(rows: &[ReactionRow], viewer: Uuid) -> Vec<SerializedReaction> {
    static ORDER: LazyLock<Option<LocaleOrder>> =
        LazyLock::new(|| LocaleOrder::new(Collation::Default));
    let mut tally: Vec<SerializedReaction> = Vec::new();
    for row in rows {
        let mine = row.profile_id == viewer;
        if let Some(entry) = tally.iter_mut().find(|entry| entry.emoji == row.emoji) {
            entry.count += 1;
            entry.mine |= mine;
        } else {
            tally.push(SerializedReaction {
                emoji: row.emoji.clone(),
                count: 1,
                mine,
            });
        }
    }
    let by_sign = |a: &str, b: &str| -> Ordering {
        ORDER
            .as_ref()
            .map_or_else(|| compare_utf16(a, b), |order| order.compare(a, b))
    };
    tally.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| by_sign(&a.emoji, &b.emoji))
    });
    tally
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct StoredMessage {
    id: String,
    sender_profile_id: Uuid,
    body: String,
    created_at: DbTime,
    kind: String,
    offer_amount: Option<f64>,
    offer_status: Option<String>,
    meta_json: Option<String>,
    deleted_at: Option<DbTime>,
    quoted_id: Option<String>,
    quoted_body: Option<String>,
    quoted_sender: Option<Uuid>,
    quoted_deleted_at: Option<DbTime>,
}

/// The last `take` messages of a thread, the newest first, with their reactions and quotes: `MESSAGE_ROW_SELECT` as the thread reads it.
///
/// # Errors
/// The database.
pub async fn newest_messages(
    db: &Db,
    conversation_id: &str,
    take: i64,
) -> Result<Vec<MessageRow>, DbError> {
    let stored: Vec<StoredMessage> = sqlx::query_as(
        r#"SELECT m."id", m."senderProfileId", m."body", m."createdAt", m."kind", m."offerAmount", m."offerStatus", m."metaJson",
                  m."deletedAt", q."id" AS "quotedId", q."body" AS "quotedBody", q."senderProfileId" AS "quotedSender",
                  q."deletedAt" AS "quotedDeletedAt"
           FROM "Message" m LEFT JOIN "Message" q ON q."id" = m."replyToId"
           WHERE m."conversationId" = $1 ORDER BY m."createdAt" DESC, m."id" DESC LIMIT $2"#,
    )
    .bind(conversation_id)
    .bind(take)
    .fetch_all(db)
    .await?;
    let ids: Vec<&str> = stored.iter().map(|row| row.id.as_str()).collect();
    let mut reactions: Vec<(String, String, Uuid)> = sqlx::query_as(
        r#"SELECT "messageId", "emoji", "profileId" FROM "MessageReaction" WHERE "messageId" = ANY($1) ORDER BY "createdAt", "id""#,
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    let rows = stored.into_iter().map(|row| {
        let own = reactions.extract_if(.., |(message, _, _)| *message == row.id);
        let reactions = own
            .map(|(_, emoji, profile_id)| ReactionRow { emoji, profile_id })
            .collect();
        let quoted = row.quoted_id.zip(row.quoted_body).zip(row.quoted_sender);
        MessageRow {
            id: row.id,
            sender_profile_id: row.sender_profile_id,
            body: row.body,
            created_at: row.created_at,
            kind: row.kind,
            offer_amount: row.offer_amount,
            offer_status: row.offer_status,
            meta_json: row.meta_json,
            deleted_at: row.deleted_at,
            reactions,
            reply_to: quoted.map(|((id, body), sender_profile_id)| QuotedRow {
                id,
                body,
                sender_profile_id,
                deleted_at: row.quoted_deleted_at,
            }),
        }
    });
    Ok(rows.collect())
}

// ---- Sending.

/// ⛔ Read it from the database, and take the sender from the session: the caller proves that the sender belongs to the thread, and
/// everybody who is not the buyer counts as the seller's side.
#[derive(Clone, Debug)]
pub struct ConvoForSend {
    pub id: String,
    pub buyer_profile_id: Uuid,
    pub seller_profile_id: Option<Uuid>,
    /// `None` in a support thread.
    pub listing_id: Option<String>,
    /// Only a visa card needs it.
    pub visa_application_id: Option<Uuid>,
}

/// The kinds without a card. The last five are lines the server writes; see [`SendRefusal`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlainKind {
    #[default]
    Text,
    Offer,
    /// The traveller asked for a person: the trip assistant is silent from here on, until `TripAi`.
    TripHelp,
    TripAi,
    Call,
    CallRequest,
    DealConfirmed,
    DealWithdrawn,
    DealRequested,
    /// It leaves the thread's preview as it is: the shop still sees what the customer wrote.
    PartnerWelcome,
    PartnerBuy,
}

impl PlainKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Offer => "offer",
            Self::TripHelp => "trip_help",
            Self::TripAi => "trip_ai",
            Self::Call => "call",
            Self::CallRequest => "call_request",
            Self::DealConfirmed => "deal_confirmed",
            Self::DealWithdrawn => "deal_withdrawn",
            Self::DealRequested => "deal_requested",
            Self::PartnerWelcome => "partner_welcome",
            Self::PartnerBuy => "partner_buy",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SendOpts {
    pub kind: PlainKind,
    /// In đồng. Ignored for every kind but an offer.
    pub offer_amount: Option<f64>,
    /// The message this one answers. One of another thread, or one taken back, is left out without an error.
    pub reply_to_id: Option<String>,
    /// The sender's own session, which the sign-in server still has. With it a text or an offer goes through `public.send_message`: the
    /// service's login may write no other words in a person's name.
    pub session: Option<Uuid>,
}

/// Nothing was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendRefusal {
    /// A NUL in the text, which no row can hold (decision 27).
    BodyNul,
    /// The sender's session has ended since the route looked.
    NoSession,
    /// Not in this thread, or one of the two has blocked the other since the route looked.
    NotInThread,
    Blocked,
    DealLineAuthor,
    DealLineBody,
    PartnerWelcomeAuthor,
    PartnerWelcomeBody,
    PartnerBuyAuthor,
    PartnerBuyBody,
    VisaAuthor,
    VisaMeta,
    VisaMismatch,
    VisaGone,
    VisaPaid,
    VisaTooLarge,
    TripAuthor,
    TripMeta,
    TripTooLarge,
    TripNotFound,
    TripConversation,
    TripTraveller,
    TripGone,
}

impl SendRefusal {
    /// The words of the TypeScript, for the log.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::BodyNul => "message_body_nul",
            Self::NoSession => "no_session",
            Self::NotInThread => "forbidden",
            Self::Blocked => "blocked",
            Self::DealLineAuthor => "deal_line_author_forbidden",
            Self::DealLineBody => "deal_line_body_invalid",
            Self::PartnerWelcomeAuthor => "partner_welcome_author_forbidden",
            Self::PartnerWelcomeBody => "partner_welcome_body_invalid",
            Self::PartnerBuyAuthor => "partner_buy_author_forbidden",
            Self::PartnerBuyBody => "partner_buy_body_invalid",
            Self::VisaAuthor => "visa_card_author_forbidden",
            Self::VisaMeta => "visa_card_meta_invalid",
            Self::VisaMismatch => "visa_card_application_mismatch",
            Self::VisaGone => "visa_card_conversation_gone",
            Self::VisaPaid => "visa_checkout_paid_not_authorable",
            Self::VisaTooLarge => "visa_card_meta_too_large",
            Self::TripAuthor => "trip_card_author_forbidden",
            Self::TripMeta => "trip_card_meta_invalid",
            Self::TripTooLarge => "trip_card_meta_too_large",
            Self::TripNotFound => "trip_card_request_not_found",
            Self::TripConversation => "trip_card_conversation_mismatch",
            Self::TripTraveller => "trip_card_traveller_mismatch",
            Self::TripGone => "trip_card_conversation_gone",
        }
    }
}

/// The visa store could not be asked. For the log: no data of an applicant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisaError(pub String);

#[derive(Debug)]
pub enum SendError {
    Refused(SendRefusal),
    Visa(VisaError),
    Db(DbError),
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refusal) => f.write_str(refusal.code()),
            Self::Visa(error) => f.write_str(&error.0),
            Self::Db(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for SendError {}

impl From<DbError> for SendError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<SendRefusal> for SendError {
    fn from(refusal: SendRefusal) -> Self {
        Self::Refused(refusal)
    }
}

/// ⛔ PostgreSQL answers a text with a NUL with an error, also where it is only looked for.
fn has_nul(text: &str) -> bool {
    text.contains('\0')
}

/// The lines only the server writes: each has one author, and a body that is letter by letter one of its lines.
fn check_line(
    convo: &ConvoForSend,
    sender: Uuid,
    kind: PlainKind,
    text: &str,
) -> Result<(), SendRefusal> {
    let seller = convo.seller_profile_id == Some(sender);
    let any_deal = |line: fn(DealKind) -> &'static str| {
        DealKind::ALL.into_iter().any(|kind| line(kind) == text)
    };
    let (author, wrong_author, body, wrong_body) = match kind {
        PlainKind::Text
        | PlainKind::Offer
        | PlainKind::TripHelp
        | PlainKind::TripAi
        | PlainKind::Call
        | PlainKind::CallRequest => return Ok(()),
        PlainKind::DealConfirmed => (
            seller,
            SendRefusal::DealLineAuthor,
            any_deal(deal_confirmed_line),
            SendRefusal::DealLineBody,
        ),
        PlainKind::DealWithdrawn => (
            seller,
            SendRefusal::DealLineAuthor,
            text == DEAL_WITHDRAWN_LINE,
            SendRefusal::DealLineBody,
        ),
        PlainKind::DealRequested => (
            convo.buyer_profile_id == sender,
            SendRefusal::DealLineAuthor,
            any_deal(deal_requested_line),
            SendRefusal::DealLineBody,
        ),
        PlainKind::PartnerWelcome => (
            seller,
            SendRefusal::PartnerWelcomeAuthor,
            PARTNER_WELCOME_LINES.contains(&text),
            SendRefusal::PartnerWelcomeBody,
        ),
        PlainKind::PartnerBuy => (
            seller,
            SendRefusal::PartnerBuyAuthor,
            text == PARTNER_BUY_LINE,
            SendRefusal::PartnerBuyBody,
        ),
    };
    if !author {
        return Err(wrong_author);
    }
    if !body {
        return Err(wrong_body);
    }
    Ok(())
}

/// A message that may be written, and what it does to its thread.
struct Draft {
    conversation_id: String,
    sender: Uuid,
    body: String,
    kind: &'static str,
    offer_amount: Option<f64>,
    meta_json: Option<String>,
    reply_to_id: Option<String>,
    session: Option<Uuid>,
    /// A card's time and line in the inbox. A text has its own.
    at: DbTime,
    preview: String,
    buyer_unread: i32,
    seller_unread: i32,
}

impl Draft {
    fn new(convo: &ConvoForSend, sender: Uuid, kind: &'static str, body: &str) -> Self {
        let from_buyer = convo.buyer_profile_id == sender;
        // One person on both sides, who tries out their own desk: a counter would never go back to nothing.
        let alone = from_buyer && convo.seller_profile_id == Some(sender);
        Self {
            conversation_id: convo.id.clone(),
            sender,
            body: body.to_owned(),
            kind,
            offer_amount: None,
            meta_json: None,
            reply_to_id: None,
            session: None,
            at: DbTime::now(),
            preview: String::new(),
            buyer_unread: i32::from(!from_buyer),
            seller_unread: i32::from(from_buyer && !alone),
        }
    }

    /// For a card, which has no text of its own. Says whether the thread is there and, when a case is named, still bound to that case.
    async fn touch_thread(
        &self,
        conn: &mut PgConnection,
        case: Option<Uuid>,
    ) -> Result<bool, DbError> {
        let touched = sqlx::query(
            r#"UPDATE "Conversation"
                  SET "lastMessageAt" = $2, "lastMessageText" = $3, "buyerUnread" = "buyerUnread" + $4, "sellerUnread" = "sellerUnread" + $5
                WHERE "id" = $1 AND ($6::uuid IS NULL OR "visaApplicationId" = $6)"#,
        )
        .bind(&self.conversation_id)
        .bind(self.at)
        .bind(&self.preview)
        .bind(self.buyer_unread)
        .bind(self.seller_unread)
        .bind(case)
        .execute(conn)
        .await?;
        Ok(touched.rows_affected() == 1)
    }

    async fn insert(&self, conn: &mut PgConnection) -> Result<SerializedMessage, DbError> {
        let id = cuid();
        // After the locks before it, so that messages stand in the order in which they got through.
        let now = DbTime::now();
        let offer = (self.kind == PlainKind::Offer.as_str()).then_some("pending");
        let plain = self.offer_amount.is_none()
            && offer.is_none()
            && self.meta_json.is_none()
            && self.reply_to_id.is_none();
        let row = sqlx::query(if plain {
            // This service's login may write no other column where nothing but such lines is written.
            r#"INSERT INTO "Message" ("id", "conversationId", "senderProfileId", "body", "kind", "createdAt") VALUES ($1, $2, $3, $4, $5, $6)"#
        } else {
            r#"INSERT INTO "Message" ("id", "conversationId", "senderProfileId", "body", "kind", "createdAt", "offerAmount", "offerStatus",
                                      "metaJson", "replyToId")
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)"#
        });
        let row = row
            .bind(&id)
            .bind(&self.conversation_id)
            .bind(self.sender)
            .bind(&self.body)
            .bind(self.kind)
            .bind(now);
        let row = if plain {
            row
        } else {
            row.bind(self.offer_amount)
                .bind(offer)
                .bind(&self.meta_json)
                .bind(&self.reply_to_id)
        };
        row.execute(&mut *conn).await?;
        let quoted: Option<(String, String, Uuid, Option<DbTime>)> = match &self.reply_to_id {
            None => None,
            // Once more: it may have been taken back in the meantime.
            Some(quoted) => {
                sqlx::query_as(
                    r#"SELECT "id", "body", "senderProfileId", "deletedAt" FROM "Message" WHERE "id" = $1"#,
                )
                .bind(quoted)
                .fetch_optional(conn)
                .await?
            }
        };
        let row = MessageRow {
            id,
            sender_profile_id: self.sender,
            body: self.body.clone(),
            created_at: now,
            kind: self.kind.to_owned(),
            offer_amount: self.offer_amount,
            offer_status: offer.map(str::to_owned),
            meta_json: self.meta_json.clone(),
            deleted_at: None,
            reactions: Vec::new(),
            reply_to: quoted.map(|(id, body, sender_profile_id, deleted_at)| QuotedRow {
                id,
                body,
                sender_profile_id,
                deleted_at,
            }),
        };
        Ok(serialize_message(&row, self.sender))
    }

    /// The offers before, the message and its thread in one.
    async fn say(
        &self,
        conn: &mut PgConnection,
        session: Uuid,
    ) -> Result<SerializedMessage, SendError> {
        let id = cuid();
        let is_offer = self.kind == PlainKind::Offer.as_str();
        let said: Said = sqlx::query_as(
            "SELECT refused, at, quoted, words, sender, deleted FROM public.send_message($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(&id)
        .bind(&self.conversation_id)
        .bind(self.sender)
        .bind(session)
        .bind(&self.body)
        .bind(is_offer)
        .bind(self.offer_amount)
        .bind(&self.reply_to_id)
        .fetch_one(conn)
        .await
        .map_err(DbError::from)?;
        let at = match (said.refused.as_deref(), said.at) {
            (None, Some(at)) => at,
            (Some("no_session"), _) => return Err(SendRefusal::NoSession.into()),
            (Some("blocked"), _) => return Err(SendRefusal::Blocked.into()),
            _ => return Err(SendRefusal::NotInThread.into()),
        };
        let quoted = said.quoted.zip(said.sender);
        let row = MessageRow {
            id,
            sender_profile_id: self.sender,
            body: self.body.clone(),
            created_at: at,
            kind: self.kind.to_owned(),
            offer_amount: self.offer_amount,
            offer_status: is_offer.then(|| "pending".to_owned()),
            meta_json: None,
            deleted_at: None,
            reactions: Vec::new(),
            reply_to: quoted.map(|(id, sender_profile_id)| QuotedRow {
                id,
                body: said.words.unwrap_or_default(),
                sender_profile_id,
                deleted_at: said.deleted,
            }),
        };
        Ok(serialize_message(&row, self.sender))
    }

    /// Message first, thread second: the order of everything without a card. What the thread shows of it is read from the message itself.
    async fn post(&self, conn: &mut PgConnection) -> Result<SerializedMessage, SendError> {
        if let Some(session) = self.session {
            return self.say(conn, session).await;
        }
        let sent = self.insert(conn).await?;
        let touched: bool = sqlx::query_scalar("SELECT public.touch_thread($1)")
            .bind(&sent.id)
            .fetch_one(conn)
            .await
            .map_err(DbError::from)?;
        if !touched {
            return Err(DbError::from(sqlx::Error::RowNotFound).into());
        }
        Ok(sent)
    }
}

/// What `public.send_message` says: why not, or when, and the message that was answered.
#[derive(sqlx::FromRow)]
struct Said {
    refused: Option<String>,
    at: Option<DbTime>,
    quoted: Option<String>,
    words: Option<String>,
    sender: Option<Uuid>,
    deleted: Option<DbTime>,
}

/// Sends a message without a card. Goes on to its end when the visitor leaves.
///
/// # Errors
/// Nothing was written. An offer whose bell or push fails is no error.
pub async fn insert_message(
    cx: &Cx,
    convo: &ConvoForSend,
    sender: Uuid,
    text: &str,
    opts: SendOpts,
) -> Result<SerializedMessage, SendError> {
    insert_message_with::<SendError, _>(cx, TxOptions::default(), convo, sender, text, opts, |_| {
        Box::pin(async { Ok(()) })
    })
    .await
}

/// [`insert_message`] with writes of the caller's (`alongside`): `before` runs first in the message's transaction, so both are saved or
/// neither is, and nobody hears of a message whose other half is missing.
///
/// # Errors
/// As [`insert_message`]. An `Err` of `before` takes everything back and comes out as it is.
pub async fn insert_message_with<E, F>(
    cx: &Cx,
    tx: TxOptions,
    convo: &ConvoForSend,
    sender: Uuid,
    text: &str,
    opts: SendOpts,
    before: F,
) -> Result<SerializedMessage, E>
where
    F: for<'t> FnOnce(&'t mut Tx<'_>) -> BoxFuture<'t, Result<(), E>> + Send + 'static,
    E: From<SendError> + From<DbError> + Send + 'static,
{
    let (own, convo, text) = (cx.clone(), convo.clone(), text.to_owned());
    cx.db
        .run_to_end(async move {
            let (sent, notice) = send(&own.db, tx, &convo, sender, &text, opts, before).await?;
            push_later(&own, notice);
            Ok(sent)
        })
        .await
}

/// Who gets a push, and what it says.
type Notice = Option<(Uuid, PushInput)>;

async fn send<E, F>(
    db: &Db,
    tx: TxOptions,
    convo: &ConvoForSend,
    sender: Uuid,
    text: &str,
    opts: SendOpts,
    before: F,
) -> Result<(SerializedMessage, Notice), E>
where
    F: for<'t> FnOnce(&'t mut Tx<'_>) -> BoxFuture<'t, Result<(), E>> + Send + 'static,
    E: From<SendError> + From<DbError> + Send + 'static,
{
    check_line(convo, sender, opts.kind, text).map_err(SendError::Refused)?;
    if has_nul(text) {
        return Err(SendError::Refused(SendRefusal::BodyNul).into());
    }
    let reply_to_id = match opts.reply_to_id.as_deref() {
        None | Some("") => None,
        Some(id) if has_nul(id) => None,
        Some(id) => quotable(db, &convo.id, id).await?,
    };
    let is_offer = opts.kind == PlainKind::Offer;
    let mut draft = Draft::new(convo, sender, opts.kind.as_str(), text);
    draft.reply_to_id = reply_to_id;
    draft.session = opts
        .session
        .filter(|_| is_offer || opts.kind == PlainKind::Text);
    draft.offer_amount = opts.offer_amount.filter(|_| is_offer);
    let sent = db
        .transaction_with(tx, move |tx| {
            Box::pin(async move {
                before(&mut *tx).await?;
                if is_offer {
                    // One offer after the other: of two at the same moment, each would counter only what it can see.
                    tx.lock(&offers_lock(&draft.conversation_id)).await?;
                    if draft.session.is_none() {
                        counter_open_offers(tx, &draft.conversation_id).await?;
                    }
                }
                Ok::<_, E>(draft.post(tx).await?)
            })
        })
        .await?;
    let other = if convo.buyer_profile_id == sender {
        convo.seller_profile_id
    } else {
        Some(convo.buyer_profile_id)
    };
    let Some(to) = other.filter(|_| is_offer) else {
        return Ok((sent, None));
    };
    // The note alone when there is no amount.
    let line = opts.offer_amount.map_or_else(
        || text.to_owned(),
        |amount| {
            let amount = format_money_full(amount, "₫", MoneyLocale::En);
            let note = if text.is_empty() { "" } else { " — " };
            format!("{OFFER_MADE_LINE} {amount}{note}{text}")
        },
    );
    let notice = match ring(db, convo, sender, to, &line, |s| cut_text(s, PREVIEW)).await {
        Ok(push) => Some((to, push)),
        Err(error) => {
            tracing::error!(%error, "[messages] notify");
            None
        }
    };
    Ok((sent, notice))
}

/// ⛔ Only a message of this thread that was not taken back.
async fn quotable(
    db: &Db,
    conversation_id: &str,
    message_id: &str,
) -> Result<Option<String>, DbError> {
    Ok(sqlx::query_scalar(
        r#"SELECT "id" FROM "Message" WHERE "id" = $1 AND "conversationId" = $2 AND "deletedAt" IS NULL"#,
    )
    .bind(message_id)
    .bind(conversation_id)
    .fetch_optional(db)
    .await?)
}

/// Held by whoever sends or accepts an offer of the thread. The TypeScript takes the same one.
fn offers_lock(conversation_id: &str) -> LockKey {
    LockKey::text(format!("offer-accept:{conversation_id}"))
}

/// Only the newest offer of a thread can be answered, whoever made the others.
async fn counter_open_offers(
    conn: &mut PgConnection,
    conversation_id: &str,
) -> Result<(), DbError> {
    sqlx::query(
        r#"UPDATE "Message" SET "offerStatus" = 'countered' WHERE "conversationId" = $1 AND "kind" = 'offer' AND "offerStatus" = 'pending'"#,
    )
    .bind(conversation_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// A text without a quote inside the caller's own transaction, for a line that belongs to what the caller writes there.
///
/// # Errors
/// The caller must take its transaction back.
pub async fn insert_text_message(
    tx: &mut Tx<'_>,
    convo: &ConvoForSend,
    sender: Uuid,
    text: &str,
) -> Result<SerializedMessage, SendError> {
    if has_nul(text) {
        return Err(SendRefusal::BodyNul.into());
    }
    let draft = Draft::new(convo, sender, PlainKind::Text.as_str(), text);
    draft.post(tx).await
}

/// Puts an offer's line into the bell of `to` and makes the push from it. The bell keeps both languages and English grouping, because the
/// page turns it for its reader; the push is read once, by one person, so it is turned here.
async fn ring(
    db: &Db,
    convo: &ConvoForSend,
    from: Uuid,
    to: Uuid,
    line: &str,
    fit: impl Fn(&str) -> String,
) -> Result<PushInput, DbError> {
    let sender = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "SELECT name, email FROM public.called_in_a_notice($1)",
    )
    .bind(from)
    .fetch_optional(db);
    let locale = sqlx::query_scalar::<_, Option<String>>("SELECT public.language_of($1)")
        .bind(to)
        .fetch_optional(db);
    let (sender, locale) = tokio::try_join!(sender, locale)?;
    let (name, email) = sender.unwrap_or_default();
    let name = name
        .filter(|name| !name.is_empty())
        .or_else(|| mask_email_handle(email.as_deref()))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Someone".to_owned());
    sqlx::query(
        r#"INSERT INTO "Notification" ("id", "recipientId", "type", "title", "body", "actorName", "conversationId", "listingId", "read", "createdAt")
           VALUES ($1, $2, 'offer', $3, $4, $3, $5, $6, false, $7)"#,
    )
    .bind(cuid())
    .bind(to)
    .bind(&name)
    .bind(fit(line))
    .bind(&convo.id)
    .bind(&convo.listing_id)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(PushInput {
        title: PushText::Plain(name),
        body: Some(PushText::Plain(fit(&in_language(
            line,
            locale.flatten().as_deref(),
        )))),
        url: Some(format!("/messages/{}", convo.id)),
        tag: Some(format!("convo-{}", convo.id)),
        badge: None,
        silent: None,
        ring: None,
    })
}

/// The reader's half of an offer's line, with the amount grouped their way. Both halves for somebody without a language.
fn in_language(line: &str, locale: Option<&str>) -> String {
    let grouped = localize_offer_line(line, money_locale(locale.unwrap_or("en")));
    let half = locale.filter(|locale| !locale.is_empty()).and_then(|own| {
        let lang = match pick_locale(Some(own)) {
            Locale2::Vi => "vi",
            Locale2::En => "en",
        };
        localize_line_head(&grouped, lang)
    });
    half.unwrap_or_else(|| grouped.into_owned())
}

fn push_later(cx: &Cx, notice: Notice) {
    let Some((to, push)) = notice else { return };
    let own = cx.clone();
    cx.db
        .spawn_tracked("messages.offer push", PUSH_LIMIT, async move {
            let sent = send_push_to_profile(&own, to, push, &PushDelivery::default()).await;
            if let Err(error) = sent {
                tracing::error!(%error, "[messages] offer push");
            }
        });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfferAction {
    Accept,
    Decline,
}

/// Accepts or declines an open offer, and says so in the thread and to the person who made it. `false`: the offer is not open, it is the
/// actor's own, or another offer of the thread was accepted before. Goes on to its end when the visitor leaves.
///
/// # Errors
/// The offer is still open then. A bell or push that fails is no error.
pub async fn act_on_offer(
    cx: &Cx,
    convo: &ConvoForSend,
    actor: Uuid,
    message_id: &str,
    action: OfferAction,
) -> Result<bool, SendError> {
    let (own, convo, message_id) = (cx.clone(), convo.clone(), message_id.to_owned());
    cx.db
        .run_to_end(async move {
            let (done, notice) = answer(&own.db, &convo, actor, &message_id, action).await?;
            push_later(&own, notice);
            Ok(done)
        })
        .await
}

async fn answer(
    db: &Db,
    convo: &ConvoForSend,
    actor: Uuid,
    message_id: &str,
    action: OfferAction,
) -> Result<(bool, Notice), SendError> {
    if has_nul(message_id) {
        return Ok((false, None));
    }
    let offer: Option<(Uuid, Option<f64>)> = sqlx::query_as(
        r#"SELECT "senderProfileId", "offerAmount" FROM "Message"
           WHERE "id" = $1 AND "conversationId" = $2 AND "kind" = 'offer' AND "offerStatus" = 'pending'"#,
    )
    .bind(message_id)
    .bind(&convo.id)
    .fetch_optional(db)
    .await
    .map_err(DbError::from)?;
    let Some((offerer, amount)) = offer.filter(|(offerer, _)| *offerer != actor) else {
        return Ok((false, None));
    };
    let head = match action {
        OfferAction::Accept => OFFER_ACCEPTED_LINE,
        OfferAction::Decline => OFFER_DECLINED_LINE,
    };
    let line = amount.map_or_else(
        || head.to_owned(),
        |amount| {
            let amount = format_money_full(float15(amount), "₫", MoneyLocale::En);
            format!("{head} — {amount}")
        },
    );
    let (thread, offer, text) = (convo.clone(), message_id.to_owned(), line.clone());
    let claimed = db
        .transaction(move |tx| {
            Box::pin(async move { claim(tx, &thread, actor, &offer, action, &text).await })
        })
        .await?;
    if !claimed {
        return Ok((false, None));
    }
    let notice = match ring(db, convo, actor, offerer, &line, str::to_owned).await {
        Ok(push) => Some((offerer, push)),
        Err(error) => {
            tracing::error!(%error, "[messages] offer-action notify");
            None
        }
    };
    Ok((true, notice))
}

/// The answer and its line, both or neither: an offer answered without a word could not be answered again.
async fn claim(
    tx: &mut Tx<'_>,
    convo: &ConvoForSend,
    actor: Uuid,
    offer: &str,
    action: OfferAction,
    line: &str,
) -> Result<bool, SendError> {
    let status = match action {
        OfferAction::Accept => "accepted",
        OfferAction::Decline => "declined",
    };
    if action == OfferAction::Accept {
        // One accepted offer in a thread. The look comes after the lock and in a statement of its own: only so it sees what the one who
        // held the lock before has saved.
        tx.lock(&offers_lock(&convo.id)).await?;
        let taken: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM "Message" WHERE "conversationId" = $1 AND "kind" = 'offer' AND "offerStatus" = 'accepted')"#,
        )
        .bind(&convo.id)
        .fetch_one(&mut **tx)
        .await
        .map_err(DbError::from)?;
        if taken {
            return Ok(false);
        }
    }
    let claimed = sqlx::query(
        r#"UPDATE "Message" SET "offerStatus" = $2 WHERE "id" = $1 AND "offerStatus" = 'pending'"#,
    )
    .bind(offer)
    .bind(status)
    .execute(&mut **tx)
    .await
    .map_err(DbError::from)?;
    if claimed.rows_affected() == 0 {
        return Ok(false);
    }
    insert_text_message(tx, convo, actor, line).await?;
    Ok(true)
}

// ---- Cards. They go out without a text; `preview` is their line in the inbox, in both languages and without a word about the applicant.

/// What a card needs from the visa store.
pub trait VisaLink: Send + Sync {
    /// The thread a case belongs to for good. `None` only if it has none: a failure must be an error.
    fn conversation_id_for<'a>(
        &'a self,
        application_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, VisaError>>;

    /// Whether the payment of a case is confirmed (`visa_applications.paid_at`).
    fn is_paid<'a>(&'a self, application_id: &'a str) -> BoxFuture<'a, Result<bool, VisaError>>;
}

/// The card's JSON if it is exactly a card of its kind.
fn checked_json<T: Serialize>(
    kind: &str,
    card: &T,
    wrong: SendRefusal,
    too_large: SendRefusal,
) -> Result<String, SendRefusal> {
    let json = js_compat::json::stringify(card).map_err(|_| wrong)?;
    parse_message_meta(kind, Some(&json)).ok_or(wrong)?;
    if utf16_len(&json) > MAX_META_JSON {
        return Err(too_large);
    }
    Ok(json)
}

/// Sends a visa card. Only the thread's shop may, only about the thread's own case, and never one that says "paid".
///
/// # Errors
/// Nothing was written.
pub async fn insert_visa_card(
    db: &Db,
    link: &dyn VisaLink,
    convo: &ConvoForSend,
    sender: Uuid,
    meta: VisaMeta,
    preview: &str,
) -> Result<SerializedMessage, SendError> {
    if convo.seller_profile_id != Some(sender) {
        return Err(SendRefusal::VisaAuthor.into());
    }
    let json = checked_json(
        meta.kind(),
        &meta,
        SendRefusal::VisaMeta,
        SendRefusal::VisaTooLarge,
    )?;
    let home = link
        .conversation_id_for(meta.application_id())
        .await
        .map_err(SendError::Visa)?;
    // The lasting link decides alone. Only a case without one is held against the thread's present case, which may still move: the UPDATE
    // asks for it again.
    let present = match home {
        Some(home) if home == convo.id => None,
        Some(_) => return Err(SendRefusal::VisaMismatch.into()),
        None => Some(
            convo
                .visa_application_id
                .filter(|case| case.to_string() == meta.application_id())
                .ok_or(SendRefusal::VisaMismatch)?,
        ),
    };
    if matches!(&meta, VisaMeta::Checkout(card) if card.status == CheckoutStatus::Paid) {
        return Err(SendRefusal::VisaPaid.into());
    }
    let mut draft = Draft::new(convo, sender, meta.kind(), "");
    draft.preview = cut_text(preview, PREVIEW);
    draft.meta_json = Some(json);
    db.transaction(move |tx| {
        Box::pin(async move {
            if !draft.touch_thread(tx, present).await? {
                return Err(match present {
                    None => SendRefusal::VisaGone.into(),
                    Some(_) => SendRefusal::VisaMismatch.into(),
                });
            }
            Ok(draft.insert(tx).await?)
        })
    })
    .await
}

/// Sends a trip card. The desk writes them, only [`TripMeta::Request`] is the traveller's; and the case must be this thread's and this
/// traveller's.
///
/// # Errors
/// Nothing was written.
pub async fn insert_trip_card(
    db: &Db,
    convo: &ConvoForSend,
    sender: Uuid,
    meta: TripMeta,
    preview: &str,
) -> Result<SerializedMessage, SendError> {
    let author = match meta {
        TripMeta::Request(_) => Some(convo.buyer_profile_id),
        TripMeta::Quote(_) | TripMeta::Status(_) | TripMeta::Step(_) => convo.seller_profile_id,
    };
    if author != Some(sender) {
        return Err(SendRefusal::TripAuthor.into());
    }
    let json = checked_json(
        meta.kind(),
        &meta,
        SendRefusal::TripMeta,
        SendRefusal::TripTooLarge,
    )?;
    if let Some((case, _)) = meta.case() {
        let row: Option<(Option<String>, Uuid)> = sqlx::query_as(
            r#"SELECT "conversationId", "profileId" FROM "TripAssistanceRequest" WHERE "id" = $1"#,
        )
        .bind(case)
        .fetch_optional(db)
        .await
        .map_err(DbError::from)?;
        let (thread, traveller) = row.ok_or(SendRefusal::TripNotFound)?;
        if thread.as_ref() != Some(&convo.id) {
            return Err(SendRefusal::TripConversation.into());
        }
        if traveller != convo.buyer_profile_id {
            return Err(SendRefusal::TripTraveller.into());
        }
    }
    let mut draft = Draft::new(convo, sender, meta.kind(), "");
    draft.preview = cut_text(preview, PREVIEW);
    draft.meta_json = Some(json);
    let traveller = convo.buyer_profile_id;
    db.transaction(move |tx| {
        Box::pin(async move {
            if let Some((case, status)) = meta.case()
                && !hold_case(tx, case, &draft.conversation_id, traveller, status).await?
            {
                return Err(SendRefusal::TripConversation.into());
            }
            if !draft.touch_thread(tx, None).await? {
                return Err(SendRefusal::TripGone.into());
            }
            Ok(draft.insert(tx).await?)
        })
    })
    .await
}

/// Proves the case once more and keeps its row until the end of the transaction. It has to be a write: a read would lock nothing. The new
/// time also moves the case up in the desk's list.
async fn hold_case(
    conn: &mut PgConnection,
    case: &str,
    conversation_id: &str,
    traveller: Uuid,
    status: Option<&str>,
) -> Result<bool, DbError> {
    let held = sqlx::query(
        r#"UPDATE "TripAssistanceRequest" SET "conversationId" = $2, "updatedAt" = $5
           WHERE "id" = $1 AND "conversationId" = $2 AND "profileId" = $3 AND ($4::text IS NULL OR "status" = $4)"#,
    )
    .bind(case)
    .bind(conversation_id)
    .bind(traveller)
    .bind(status)
    .bind(DbTime::now())
    .execute(conn)
    .await?;
    Ok(held.rows_affected() == 1)
}

async fn stored_card(
    db: &Db,
    conversation_id: &str,
    message_id: &str,
    kind: &str,
) -> Result<Option<MessageMeta>, DbError> {
    let json: Option<Option<String>> = sqlx::query_scalar(
        r#"SELECT "metaJson" FROM "Message" WHERE "id" = $1 AND "conversationId" = $2 AND "kind" = $3"#,
    )
    .bind(message_id)
    .bind(conversation_id)
    .bind(kind)
    .fetch_optional(db)
    .await?;
    Ok(parse_message_meta(kind, json.flatten().as_deref()))
}

async fn store_card(db: &Db, message_id: &str, json: String) -> Result<(), DbError> {
    let (own, id) = (db.clone(), message_id.to_owned());
    db.run_to_end(async move {
        let stored = sqlx::query(r#"UPDATE "Message" SET "metaJson" = $2 WHERE "id" = $1"#)
            .bind(id)
            .bind(json)
            .execute(own.one_write())
            .await?;
        if stored.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound.into());
        }
        Ok(())
    })
    .await
}

/// Moves a step card on; everything else in it stays. `None`: there is no such card. ⛔ The caller has checked that the actor belongs to the
/// thread, here and in the next two. Nothing tells the other side's page, which asks again by itself.
///
/// # Errors
/// The database.
pub async fn set_visa_step_state(
    db: &Db,
    conv: &str,
    msg: &str,
    s: StepState,
) -> Result<Option<VisaStepMeta>, DbError> {
    let Some(MessageMeta::VisaStep(mut card)) = stored_card(db, conv, msg, "visa_step").await?
    else {
        return Ok(None);
    };
    card.state = s;
    let Ok(json) = js_compat::json::stringify(&card) else {
        return Ok(None);
    };
    store_card(db, msg, json).await?;
    Ok(Some(card))
}

/// Closes a picker card or opens it again. `selected` is what the applicant chose, for the eye only; without one, or with an empty one, the
/// earlier choice stays.
///
/// # Errors
/// The database.
pub async fn set_visa_picker_state(
    db: &Db,
    conv: &str,
    msg: &str,
    s: PickerState,
    selected: Option<&str>,
) -> Result<Option<VisaPickerMeta>, DbError> {
    let Some(MessageMeta::VisaPicker(mut card)) = stored_card(db, conv, msg, "visa_picker").await?
    else {
        return Ok(None);
    };
    card.state = s;
    if let Some(selected) = selected.filter(|id| !id.is_empty()) {
        if !is_rental_check_id(selected) {
            return Ok(None);
        }
        card.selected_listing_id = Some(selected.to_owned());
    }
    let Ok(json) = js_compat::json::stringify(&card) else {
        return Ok(None);
    };
    store_card(db, msg, json).await?;
    Ok(Some(card))
}

/// Stamps the thread's newest checkout card. "Paid" is not taken from the caller: the visa store must have the payment already, and a store
/// that cannot be asked has none. `false`: nothing was changed.
///
/// # Errors
/// The database.
pub async fn set_visa_checkout_status(
    db: &Db,
    link: &dyn VisaLink,
    conv: &str,
    app: &str,
    s: CheckoutStamp,
) -> Result<bool, DbError> {
    let status = match s {
        CheckoutStamp::Failed => CheckoutStatus::Failed,
        CheckoutStamp::Paid => match link.is_paid(app).await {
            Ok(true) => CheckoutStatus::Paid,
            Ok(false) => return Ok(false),
            Err(error) => {
                tracing::error!(error = %error.0, "[messages] visa paid-evidence lookup failed");
                return Ok(false);
            }
        },
    };
    let bound: Option<Option<Uuid>> =
        sqlx::query_scalar(r#"SELECT "visaApplicationId" FROM "Conversation" WHERE "id" = $1"#)
            .bind(conv)
            .fetch_optional(db)
            .await?;
    if bound.flatten().is_none_or(|case| case.to_string() != app) {
        return Ok(false);
    }
    let newest: Option<(String, Option<String>)> = sqlx::query_as(
        r#"SELECT "id", "metaJson" FROM "Message" WHERE "conversationId" = $1 AND "kind" = 'visa_checkout'
           ORDER BY "createdAt" DESC, "id" DESC LIMIT 1"#,
    )
    .bind(conv)
    .fetch_optional(db)
    .await?;
    let Some((id, json)) = newest else {
        return Ok(false);
    };
    let Some(MessageMeta::VisaCheckout(mut card)) =
        parse_message_meta("visa_checkout", json.as_deref())
    else {
        return Ok(false);
    };
    if card.application_id != app {
        return Ok(false);
    }
    card.status = status;
    let Ok(json) = js_compat::json::stringify(&card) else {
        return Ok(false);
    };
    store_card(db, &id, json).await?;
    Ok(true)
}

#[cfg(test)]
#[path = "messages_tests.rs"]
mod tests;
