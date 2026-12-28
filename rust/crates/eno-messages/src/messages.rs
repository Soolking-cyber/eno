//! `src/lib/messages.ts`; unit `gap-lib#4`, note `gap-lib-4.md`.

use eno_db::BoxFuture;
use eno_db::Db;
use eno_db::DbError;
use eno_db::Tx;
use eno_db::TxOptions;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct CheckoutStamp {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisaPickerMeta {
    pub v: Value,
    pub application_id: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_listing_id: Option<String>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PickerState {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisaStepMeta {
    pub v: Value,
    pub step: Value,
    pub application_id: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_review: Option<Vec<String>>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct StepState {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TripMeta {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct VisaMeta {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedReplyTo {
    pub id: String,
    pub body: String,
    pub mine: bool,
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedReaction {
    pub emoji: String,
    pub count: f64,
    pub mine: bool,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ReactionRow {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct QuotedRow {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct VisaError {}

#[derive(Clone, Debug)]
pub struct ConvoForSend {
    pub id: String,
    pub buyer_profile_id: Uuid,
    pub seller_profile_id: Option<Uuid>,
    pub listing_id: Option<String>,
    pub visa_application_id: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlainKind {
    Text,
    Offer,
    TripHelp,
    TripAi,
    Call,
    CallRequest,
    DealConfirmed,
    DealWithdrawn,
    DealRequested,
    PartnerWelcome,
    PartnerBuy,
}

#[derive(Clone, Debug)]
pub struct SendOpts {
    pub kind: PlainKind,
    pub offer_amount: Option<f64>,
    pub reply_to_id: Option<String>,
}

/// `code()` gives the TypeScript words of 1.4 to 1.6 (logs and tests compare them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendRefusal {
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

#[derive(Debug)]
pub enum SendError {
    Refused(SendRefusal),
    Visa(VisaError),
    Db(DbError),
}

/// What all plain callers use.
pub async fn insert_message(
    db: &Db,
    convo: &ConvoForSend,
    sender: Uuid,
    text: &str,
    opts: SendOpts,
) -> Result<SerializedMessage, SendError> {
    todo!()
}

/// `alongside`: `before` runs first in the message's transaction; its Err rolls everything back and comes out as it is.
pub async fn insert_message_with<E, F>(
    db: &Db,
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
    todo!()
}

/// Kind `text`, no quote, inside a caller's own transaction (job-dms, zalo-invite, schools-ask, share).
pub async fn insert_text_message(
    tx: &mut Tx<'_>,
    convo: &ConvoForSend,
    sender: Uuid,
    text: &str,
) -> Result<SerializedMessage, SendError> {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfferAction {
    Accept,
    Decline,
}

pub async fn act_on_offer(
    db: &Db,
    convo: &ConvoForSend,
    actor: Uuid,
    message_id: &str,
    action: OfferAction,
) -> Result<bool, SendError> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct MessageRow {
    pub reactions: Vec<ReactionRow>,
    pub reply_to: Option<QuotedRow>,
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

pub fn serialize_message(row: &MessageRow, viewer: Uuid) -> SerializedMessage {
    todo!()
}

pub fn fold_reactions(rows: &[ReactionRow], viewer: Uuid) -> Vec<SerializedReaction> {
    todo!()
}

/// Each kind with its card; the owner replaces `Value` by the card's own type.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum MessageMeta {
    VisaStep(Value),
    VisaCheckout(Value),
    VisaResult(Value),
    VisaPicker(Value),
    TripQuote(Value),
    TripStatus(Value),
    TripStep(Value),
    TripRequest(Value),
    Availability(Value),
}

pub fn parse_message_meta(kind: &str, meta_json: Option<&str>) -> Option<MessageMeta> {
    todo!()
}

pub fn is_card_kind(k: &str) -> bool {
    todo!()
}

pub fn is_visa_payload_field_name(n: &str) -> bool {
    todo!()
}

pub trait VisaLink {}

pub async fn insert_visa_card(
    db: &Db,
    link: &dyn VisaLink,
    convo: &ConvoForSend,
    sender: Uuid,
    meta: VisaMeta,
    preview: &str,
) -> Result<SerializedMessage, SendError> {
    todo!()
}

pub async fn insert_trip_card(
    db: &Db,
    convo: &ConvoForSend,
    sender: Uuid,
    meta: TripMeta,
    preview: &str,
) -> Result<SerializedMessage, SendError> {
    todo!()
}

pub async fn set_visa_step_state(
    db: &Db,
    conv: &str,
    msg: &str,
    s: StepState,
) -> Result<Option<VisaStepMeta>, DbError> {
    todo!()
}

pub async fn set_visa_picker_state(
    db: &Db,
    conv: &str,
    msg: &str,
    s: PickerState,
    selected: Option<&str>,
) -> Result<Option<VisaPickerMeta>, DbError> {
    todo!()
}

pub async fn set_visa_checkout_status(
    db: &Db,
    link: &dyn VisaLink,
    conv: &str,
    app: &str,
    s: CheckoutStamp,
) -> Result<bool, DbError> {
    todo!()
}
