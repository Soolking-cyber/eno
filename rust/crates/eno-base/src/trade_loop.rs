//! `src/lib/trade-loop.ts`; unit `shared:lib#59`, note `shared-lib-59.md`.
//!
//! The rules of "who bought it?": the seller names a buyer, the buyer answers. Nothing here reads or writes; the callers write with the
//! facts they decided on as the condition of the write.
//!
//! Not ported, for want of a caller: `nextConfirmPrompt`, `countsAsSale`, `canPromptReview`, `SALE_STATES`, `SOLD_CHANNELS`.

use eno_db::DbTime;
use js_compat::{
    date::time_clip,
    json, number,
    text::{trim, utf16_truncate},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::trust_math::DAY_MS;

pub const CONFIRM_WINDOW_DAYS: i64 = 14;
pub const PROMPT_COOLDOWN_HOURS: i64 = 120;
/// How often one buyer may be asked about one listing.
pub const MAX_MARK_SOLD_ASKS: f64 = 3.0;
pub const MAX_PLATFORM_LEN: usize = 60;
pub const SALE_PRICE_MIN_FRACTION: f64 = 0.05;
pub const SALE_PRICE_MAX_MULTIPLE: f64 = 2.0;
pub const SALE_PRICE_ABS_MAX: f64 = 1_000_000_000_000.0;
pub const MAX_BUYER_HISTORY: usize = 50;
pub const SALE_CONFIRM_NOTIFICATION: &str = "sale_confirm";

/// The columns a relist sets to NULL, all of them: a relisted item is a new sale.
pub const REACTIVATION_SALE_RESET: [&str; 9] = [
    "soldAt",
    "soldChannel",
    "soldToProfileId",
    "soldPlatform",
    "salePrice",
    "saleConfirmedAt",
    "saleDeclinedAt",
    "saleBuyerHistory",
    "saleConfirmPromptedAt",
];

/// The columns of `Listing` the rules read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaleFacts {
    pub status: String,
    pub compliance_status: Option<String>,
    pub sold_channel: Option<String>,
    pub sold_to_profile_id: Option<String>,
    pub sold_at: Option<DbTime>,
    pub sale_price: Option<f64>,
    pub sale_confirmed_at: Option<DbTime>,
    pub sale_declined_at: Option<DbTime>,
    pub sale_buyer_history: Option<String>,
    pub sale_confirm_prompted_at: Option<DbTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SaleState {
    Unsold,
    Unattributed,
    OffPlatform,
    AwaitingBuyer,
    Confirmed,
    Declined,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DenyReason {
    NotSeller,
    ListingUnavailable,
    InvalidChannel,
    NoBuyerNamed,
    BuyerNotInConversations,
    BuyerIsSeller,
    BuyerDeclined,
    InvalidPrice,
    NotSold,
    SellerCannotConfirm,
    NotTheBuyer,
    AlreadyConfirmed,
    AlreadyDeclined,
    ConfirmWindowClosed,
    AskBudgetExhausted,
    NotConfirmed,
}

impl DenyReason {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotSeller => "not_seller",
            Self::ListingUnavailable => "listing_unavailable",
            Self::InvalidChannel => "invalid_channel",
            Self::NoBuyerNamed => "no_buyer_named",
            Self::BuyerNotInConversations => "buyer_not_in_conversations",
            Self::BuyerIsSeller => "buyer_is_seller",
            Self::BuyerDeclined => "buyer_declined",
            Self::InvalidPrice => "invalid_price",
            Self::NotSold => "not_sold",
            Self::SellerCannotConfirm => "seller_cannot_confirm",
            Self::NotTheBuyer => "not_the_buyer",
            Self::AlreadyConfirmed => "already_confirmed",
            Self::AlreadyDeclined => "already_declined",
            Self::ConfirmWindowClosed => "confirm_window_closed",
            Self::AskBudgetExhausted => "ask_budget_exhausted",
            Self::NotConfirmed => "not_confirmed",
        }
    }
}

/// JavaScript's "there is a value": `null` and `''` are none.
fn named(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.is_empty())
}

/// One buyer of `saleBuyerHistory`. Times are milliseconds since 1970, as stored.
#[derive(Clone, Debug, PartialEq)]
pub struct BuyerHistoryEntry {
    pub id: String,
    pub asked_at: f64,
    /// `None`: not written down. `Some(None)`: asked without a price.
    pub asked_price: Option<Option<f64>>,
    pub asks: Option<f64>,
    pub declined_at: Option<f64>,
}

/// The stored history. Anything that is not an entry is dropped, and a text that is not a list is an empty one.
#[must_use]
pub fn parse_buyer_history(raw: Option<&str>) -> Vec<BuyerHistoryEntry> {
    let Some(Ok(Value::Array(rows))) = named(raw).map(json::parse) else {
        return Vec::new();
    };
    let finite = |value: Option<&Value>| value.and_then(Value::as_f64).filter(|n| n.is_finite());
    rows.iter()
        .filter_map(|row| {
            let id = named(row.get("i").and_then(Value::as_str))?;
            Some(BuyerHistoryEntry {
                id: id.to_owned(),
                asked_at: finite(row.get("a"))?,
                asked_price: match row.get("p") {
                    Some(Value::Null) => Some(None),
                    price => finite(price).map(Some),
                },
                asks: finite(row.get("n")).filter(|n| *n > 0.0),
                declined_at: finite(row.get("d")),
            })
        })
        .collect()
}

#[derive(Serialize)]
struct Stored<'a> {
    i: &'a str,
    a: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    p: Option<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    n: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    d: Option<f64>,
}

fn newest(mut list: Vec<&BuyerHistoryEntry>, most: usize) -> Vec<&BuyerHistoryEntry> {
    list.drain(..list.len().saturating_sub(most));
    list
}

/// The text to store, `None` for no entry. Over the cap, the declines are kept before the asks, the newest of each.
#[must_use]
pub fn serialize_buyer_history(entries: &[BuyerHistoryEntry]) -> Option<String> {
    if entries.is_empty() {
        return None;
    }
    let kept: Vec<&BuyerHistoryEntry> = if entries.len() > MAX_BUYER_HISTORY {
        let (declined, asked): (Vec<_>, Vec<_>) =
            entries.iter().partition(|e| e.declined_at.is_some());
        let mut kept = newest(declined, MAX_BUYER_HISTORY - 1);
        let remaining = MAX_BUYER_HISTORY - kept.len();
        kept.extend(newest(asked, remaining));
        kept
    } else {
        entries.iter().collect()
    };
    let stored: Vec<Stored<'_>> = kept
        .into_iter()
        .map(|e| Stored {
            i: &e.id,
            a: e.asked_at,
            p: e.asked_price,
            n: e.asks,
            d: e.declined_at,
        })
        .collect();
    // Texts and numbers cannot fail to be written.
    json::stringify(&stored).ok()
}

#[must_use]
pub fn buyer_history_entry(raw: Option<&str>, buyer_profile_id: &str) -> Option<BuyerHistoryEntry> {
    parse_buyer_history(raw)
        .into_iter()
        .find(|e| e.id == buyer_profile_id)
}

#[must_use]
pub fn sale_state(facts: &SaleFacts) -> SaleState {
    if facts.status != "sold" {
        return SaleState::Unsold;
    }
    let channel = facts.sold_channel.as_deref();
    let eno_buyer = channel == Some("eno") && named(facts.sold_to_profile_id.as_deref()).is_some();
    if facts.sale_declined_at.is_some() && eno_buyer {
        SaleState::Declined
    } else if facts.sale_confirmed_at.is_some() && eno_buyer {
        SaleState::Confirmed
    } else if channel == Some("external") {
        SaleState::OffPlatform
    } else if eno_buyer {
        SaleState::AwaitingBuyer
    } else {
        SaleState::Unattributed
    }
}

/// What a mark-sold asks for. `sale_price` as the route has read it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkSoldInput {
    pub channel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buyer_profile_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sale_price: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct MarkSoldContext {
    pub actor_profile_id: Option<String>,
    pub seller_profile_id: Option<String>,
    /// Wins over the one in `facts` when there is one.
    pub compliance_status: Option<String>,
    pub asking_price: Option<f64>,
    pub conversation_buyer_profile_ids: Vec<String>,
    pub facts: SaleFacts,
    pub now: DbTime,
}

/// The columns a mark-sold writes.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkSoldPatch {
    pub status: &'static str,
    pub sold_channel: Option<&'static str>,
    pub sold_to_profile_id: Option<String>,
    pub sold_platform: Option<String>,
    pub sold_at: DbTime,
    pub sale_price: Option<f64>,
    pub sale_confirmed_at: Option<DbTime>,
    /// Always NULL.
    pub sale_declined_at: Option<DbTime>,
    pub sale_buyer_history: Option<String>,
    pub sale_confirm_prompted_at: Option<DbTime>,
}

/// # Errors
/// When the actor does not own the storefront, or the listing is taken down.
pub fn can_mark_sold(
    actor_profile_id: Option<&str>,
    seller_profile_id: Option<&str>,
    compliance_status: Option<&str>,
) -> Result<(), DenyReason> {
    match (named(actor_profile_id), named(seller_profile_id)) {
        (Some(actor), Some(seller)) if actor == seller => {}
        _ => return Err(DenyReason::NotSeller),
    }
    if compliance_status == Some("taken_down") {
        return Err(DenyReason::ListingUnavailable);
    }
    Ok(())
}

/// # Errors
/// When this buyer may not be named: the seller, a stranger to the seller, or one who has said no.
pub fn can_name_buyer(
    buyer_profile_id: &str,
    seller_profile_id: Option<&str>,
    conversation_buyer_profile_ids: &[String],
    facts: &SaleFacts,
) -> Result<(), DenyReason> {
    if named(seller_profile_id).is_none_or(|seller| seller == buyer_profile_id) {
        return Err(DenyReason::BuyerIsSeller);
    }
    if !conversation_buyer_profile_ids
        .iter()
        .any(|id| id == buyer_profile_id)
    {
        return Err(DenyReason::BuyerNotInConversations);
    }
    let declined = buyer_history_entry(facts.sale_buyer_history.as_deref(), buyer_profile_id)
        .is_some_and(|e| e.declined_at.is_some());
    let declined_now = facts.sale_declined_at.is_some()
        && facts.sold_to_profile_id.as_deref() == Some(buyer_profile_id);
    if declined || declined_now {
        return Err(DenyReason::BuyerDeclined);
    }
    Ok(())
}

/// What a price field said.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PriceInput {
    NotSaid,
    Invalid,
    Price(f64),
}

/// `raw` is the field of a body, `None` when it has none.
#[must_use]
pub fn normalize_sale_price(raw: Option<&Value>, asking: Option<f64>) -> PriceInput {
    match raw {
        None | Some(Value::Null) => PriceInput::NotSaid,
        Some(Value::String(text)) => match trim(text) {
            "" => PriceInput::NotSaid,
            text => price_of(number::from_text(text), asking),
        },
        Some(Value::Number(n)) => price_of(n.as_f64().unwrap_or(f64::NAN), asking),
        Some(_) => PriceInput::Invalid,
    }
}

fn price_of(n: f64, asking: Option<f64>) -> PriceInput {
    if !n.is_finite() || n <= 0.0 {
        return PriceInput::Invalid;
    }
    let price = number::round(n);
    if price <= 0.0 || price > SALE_PRICE_ABS_MAX {
        return PriceInput::Invalid;
    }
    if let Some(asking) = asking.filter(|a| a.is_finite() && *a > 0.0)
        && (price < asking * SALE_PRICE_MIN_FRACTION || price > asking * SALE_PRICE_MAX_MULTIPLE)
    {
        return PriceInput::Invalid;
    }
    PriceInput::Price(price)
}

/// `new Date(ms)`; `None` for an invalid date, and beyond the year 9999.
fn moment(ms: f64) -> Option<DbTime> {
    let ms = time_clip(ms);
    // Whole and within 8.64e15 after `time_clip`, so the cast is exact.
    ms.is_finite()
        .then(|| DbTime::from_millis(ms as i64))
        .flatten()
}

#[allow(clippy::cast_precision_loss)]
fn millis(time: DbTime) -> f64 {
    time.millis() as f64
}

/// What a mark-sold writes, or why not.
///
/// # Errors
/// The reasons of [`can_mark_sold`] and [`can_name_buyer`], a channel or a price that is none, a confirmed sale, no buyer, and no asks
/// left.
pub fn validate_mark_sold(
    input: &MarkSoldInput,
    ctx: &MarkSoldContext,
) -> Result<MarkSoldPatch, DenyReason> {
    let facts = &ctx.facts;
    can_mark_sold(
        ctx.actor_profile_id.as_deref(),
        ctx.seller_profile_id.as_deref(),
        ctx.compliance_status
            .as_deref()
            .or(facts.compliance_status.as_deref()),
    )?;
    let channel = match input.channel.as_deref() {
        None => None,
        Some("eno") => Some("eno"),
        Some("external") => Some("external"),
        Some(_) => return Err(DenyReason::InvalidChannel),
    };
    let price = match input.sale_price.map(|n| price_of(n, ctx.asking_price)) {
        None | Some(PriceInput::NotSaid) => None,
        Some(PriceInput::Price(price)) => Some(price),
        Some(PriceInput::Invalid) => return Err(DenyReason::InvalidPrice),
    };
    let confirmed = sale_state(facts) == SaleState::Confirmed;
    if confirmed && channel != Some("eno") {
        return Err(DenyReason::AlreadyConfirmed);
    }
    // As for a sale outside and one without attribution; the history and the last ask stay.
    let mut patch = MarkSoldPatch {
        status: "sold",
        sold_channel: channel,
        sold_to_profile_id: None,
        sold_platform: None,
        sold_at: ctx.now,
        sale_price: price,
        sale_confirmed_at: None,
        sale_declined_at: None,
        sale_buyer_history: facts.sale_buyer_history.clone(),
        sale_confirm_prompted_at: facts.sale_confirm_prompted_at,
    };
    match channel {
        Some("external") => {
            let platform = trim(input.platform.as_deref().unwrap_or(""));
            let platform = utf16_truncate(platform, MAX_PLATFORM_LEN);
            patch.sold_platform = Some(platform).filter(|p| !p.is_empty());
            return Ok(patch);
        }
        None => return Ok(patch),
        Some(_) => {}
    }

    let buyer = trim(input.buyer_profile_id.as_deref().unwrap_or(""));
    if buyer.is_empty() {
        return Err(DenyReason::NoBuyerNamed);
    }
    can_name_buyer(
        buyer,
        ctx.seller_profile_id.as_deref(),
        &ctx.conversation_buyer_profile_ids,
        facts,
    )?;
    let mut history = parse_buyer_history(facts.sale_buyer_history.as_deref());
    let prior = history.iter().find(|e| e.id == buyer).cloned();
    let same_buyer_now = facts.sold_channel.as_deref() == Some("eno")
        && facts.sold_to_profile_id.as_deref() == Some(buyer);
    let no_op = same_buyer_now && facts.sale_price == price;
    let already_asked = prior.is_some() || same_buyer_now;
    if confirmed && !no_op {
        return Err(DenyReason::AlreadyConfirmed);
    }
    let anchor = match &prior {
        Some(prior) => moment(prior.asked_at),
        None => Some(facts.sold_at.filter(|_| same_buyer_now).unwrap_or(ctx.now)),
    };
    let last_asked_price = match &prior {
        Some(prior) => prior.asked_price,
        None => same_buyer_now.then_some(facts.sale_price),
    };
    let same_question = last_asked_price == Some(price);
    let asks_so_far = prior.as_ref().and_then(|p| p.asks).unwrap_or(0.0);
    let can_ask_again = within_confirm_window(anchor, ctx.now) && asks_so_far < MAX_MARK_SOLD_ASKS;
    if already_asked && !same_question && !can_ask_again {
        return Err(DenyReason::AskBudgetExhausted);
    }
    let ask_now = !already_asked || !same_question;
    if prior.is_none() {
        history.push(BuyerHistoryEntry {
            id: buyer.to_owned(),
            // Without a prior entry the anchor is `soldAt` or now.
            asked_at: millis(anchor.unwrap_or(ctx.now)),
            asked_price: Some(price),
            asks: Some(if ask_now { 1.0 } else { 0.0 }),
            declined_at: None,
        });
    } else if ask_now {
        for entry in history.iter_mut().filter(|e| e.id == buyer) {
            entry.asked_price = Some(price);
            entry.asks = Some(asks_so_far + 1.0);
        }
    }
    patch.sold_to_profile_id = Some(buyer.to_owned());
    patch.sold_at = facts.sold_at.filter(|_| no_op).unwrap_or(ctx.now);
    patch.sale_confirmed_at = facts.sale_confirmed_at.filter(|_| no_op);
    patch.sale_buyer_history = serialize_buyer_history(&history);
    if ask_now {
        patch.sale_confirm_prompted_at = Some(ctx.now);
    }
    Ok(patch)
}

/// Whether this patch puts a question to its buyer: the count of asks grew.
#[must_use]
pub fn mark_sold_asks(patch: &MarkSoldPatch, history_before: Option<&str>) -> bool {
    let Some(buyer) = named(patch.sold_to_profile_id.as_deref()) else {
        return false;
    };
    let asks = |raw| {
        buyer_history_entry(raw, buyer)
            .and_then(|e| e.asks)
            .unwrap_or(0.0)
    };
    patch.sold_channel == Some("eno")
        && asks(patch.sale_buyer_history.as_deref()) > asks(history_before)
}

/// A thing that was sold, not a service, a rental or an event.
#[must_use]
pub fn is_goods_sale(listing_type: Option<&str>, category_slug: Option<&str>) -> bool {
    matches!(
        named(listing_type).unwrap_or("sell"),
        "sell" | "wholesale" | "free"
    ) && !matches!(category_slug, Some("rentals" | "community-events"))
}

/// Whether `actor` may answer "did you buy this?". Who asks is judged before what the answer would do.
///
/// # Errors
/// The reason it may not.
pub fn can_respond_to_sale(
    actor_profile_id: Option<&str>,
    seller_profile_id: Option<&str>,
    facts: &SaleFacts,
    now: DbTime,
) -> Result<(), DenyReason> {
    let state = sale_state(facts);
    if state == SaleState::Unsold {
        return Err(DenyReason::NotSold);
    }
    let (Some(actor), Some(seller)) = (named(actor_profile_id), named(seller_profile_id)) else {
        return Err(DenyReason::NotTheBuyer);
    };
    if actor == seller {
        return Err(DenyReason::SellerCannotConfirm);
    }
    if named(facts.sold_to_profile_id.as_deref()) != Some(actor) {
        return Err(DenyReason::NotTheBuyer);
    }
    if facts.compliance_status.as_deref() == Some("taken_down") {
        return Err(DenyReason::ListingUnavailable);
    }
    match state {
        SaleState::Confirmed => Err(DenyReason::AlreadyConfirmed),
        SaleState::Declined => Err(DenyReason::AlreadyDeclined),
        SaleState::AwaitingBuyer if within_confirm_window(confirm_window_anchor(facts), now) => {
            Ok(())
        }
        SaleState::AwaitingBuyer => Err(DenyReason::ConfirmWindowClosed),
        _ => Err(DenyReason::NoBuyerNamed),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuyerAnswer {
    Yes,
    No,
}

/// The columns an answer writes.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuyerResponsePatch {
    pub sale_confirmed_at: Option<DbTime>,
    pub sale_declined_at: Option<DbTime>,
    pub sale_buyer_history: Option<String>,
}

#[must_use]
pub fn buyer_response_patch(
    answer: BuyerAnswer,
    now: DbTime,
    facts: &SaleFacts,
) -> BuyerResponsePatch {
    if answer == BuyerAnswer::Yes {
        return BuyerResponsePatch {
            sale_confirmed_at: Some(now),
            sale_declined_at: None,
            sale_buyer_history: facts.sale_buyer_history.clone(),
        };
    }
    let mut history = parse_buyer_history(facts.sale_buyer_history.as_deref());
    if let Some(buyer) = named(facts.sold_to_profile_id.as_deref()) {
        if history.iter().any(|e| e.id == buyer) {
            for entry in history.iter_mut().filter(|e| e.id == buyer) {
                entry.declined_at = Some(millis(now));
            }
        } else {
            history.push(BuyerHistoryEntry {
                id: buyer.to_owned(),
                asked_at: millis(now),
                asked_price: None,
                asks: None,
                declined_at: Some(millis(now)),
            });
        }
    }
    BuyerResponsePatch {
        sale_confirmed_at: None,
        sale_declined_at: Some(now),
        sale_buyer_history: serialize_buyer_history(&history),
    }
}

/// The entry of the buyer the sale names.
fn entry_of_buyer(facts: &SaleFacts) -> Option<BuyerHistoryEntry> {
    let buyer = named(facts.sold_to_profile_id.as_deref())?;
    buyer_history_entry(facts.sale_buyer_history.as_deref(), buyer)
}

/// From when the answer window counts: the first ask of this buyer, else the sale.
#[must_use]
pub fn confirm_window_anchor(facts: &SaleFacts) -> Option<DbTime> {
    match entry_of_buyer(facts) {
        Some(entry) => moment(entry.asked_at),
        None => facts.sold_at,
    }
}

#[must_use]
pub fn within_confirm_window(anchor: Option<DbTime>, now: DbTime) -> bool {
    anchor.is_some_and(|anchor| {
        (0..=CONFIRM_WINDOW_DAYS * DAY_MS).contains(&(now.millis() - anchor.millis()))
    })
}

/// The price of a confirmed sale that counts, for the price guidance.
#[must_use]
pub fn sale_price_for_guidance(facts: &SaleFacts) -> Option<f64> {
    let counts = facts.compliance_status.as_deref() != Some("taken_down")
        && sale_state(facts) == SaleState::Confirmed;
    counts
        .then(|| confirm_prompt_price(facts))
        .flatten()
        .filter(|p| p.is_finite() && *p > 0.0)
}

/// The price the buyer was shown.
#[must_use]
pub fn confirm_prompt_price(facts: &SaleFacts) -> Option<f64> {
    match entry_of_buyer(facts).and_then(|e| e.asked_price) {
        Some(asked) => asked,
        None => facts.sale_price,
    }
}

#[must_use]
pub fn may_review_deal(
    facts: &SaleFacts,
    viewer_profile_id: Option<&str>,
    accepted_offer_in_thread: bool,
) -> bool {
    let Some(viewer) = named(viewer_profile_id) else {
        return false;
    };
    if facts.compliance_status.as_deref() == Some("taken_down")
        || buyer_history_entry(facts.sale_buyer_history.as_deref(), viewer)
            .is_some_and(|e| e.declined_at.is_some())
    {
        return false;
    }
    let state = sale_state(facts);
    if facts.sold_to_profile_id.as_deref() == Some(viewer)
        && matches!(state, SaleState::Confirmed | SaleState::AwaitingBuyer)
    {
        return true;
    }
    accepted_offer_in_thread && matches!(state, SaleState::Unsold | SaleState::Unattributed)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lines(files: &[&'static str]) -> impl Iterator<Item = Value> {
        files
            .iter()
            .flat_map(|file| file.lines())
            .map(|line| json::parse(line).unwrap())
    }

    fn time(value: &Value) -> Option<DbTime> {
        let text = value.as_str()?;
        moment(js_compat::date::parse(text).unwrap())
    }

    fn text(value: &Value) -> Option<String> {
        value.as_str().map(str::to_owned)
    }

    fn facts(f: &Value) -> SaleFacts {
        SaleFacts {
            status: text(&f["status"]).unwrap(),
            compliance_status: text(&f["complianceStatus"]),
            sold_channel: text(&f["soldChannel"]),
            sold_to_profile_id: text(&f["soldToProfileId"]),
            sold_at: time(&f["soldAt"]),
            sale_price: f["salePrice"].as_f64(),
            sale_confirmed_at: time(&f["saleConfirmedAt"]),
            sale_declined_at: time(&f["saleDeclinedAt"]),
            sale_buyer_history: text(&f["saleBuyerHistory"]),
            sale_confirm_prompted_at: time(&f["saleConfirmPromptedAt"]),
        }
    }

    /// Both sides as `JSON.stringify` writes them, so that `1` and `1.0` are one number.
    fn same(got: &impl Serialize, want: &Value, context: &Value) {
        let got: Value = serde_json::from_str(&json::stringify(got).unwrap()).unwrap();
        let want: Value = serde_json::from_str(&json::stringify(want).unwrap()).unwrap();
        assert_eq!(got, want, "{context}");
    }

    fn reason(result: Result<(), DenyReason>) -> Option<&'static str> {
        result.err().map(DenyReason::as_str)
    }

    #[test]
    fn reads_as_typescript() {
        let files = [
            include_str!("../tests/fixtures/shared-lib-59_reads_0.jsonl"),
            include_str!("../tests/fixtures/shared-lib-59_reads_1.jsonl"),
            include_str!("../tests/fixtures/shared-lib-59_reads_2.jsonl"),
            include_str!("../tests/fixtures/shared-lib-59_reads_3.jsonl"),
        ];
        let mut compared = 0;
        for case in lines(&files) {
            let f = facts(&case["f"]);
            let history = f.sale_buyer_history.as_deref();
            let actor = case["actor"].as_str();
            let seller = case["seller"].as_str();
            let viewer = case["viewer"].as_str();
            let now = time(&case["now"]).unwrap();
            let conversations = ["B".to_owned(), "S".to_owned()];
            let patch = MarkSoldPatch {
                status: "sold",
                sold_channel: case["channel"]
                    .as_str()
                    .map(|channel| if channel == "eno" { "eno" } else { "external" }),
                sold_to_profile_id: text(&case["to"]),
                sold_platform: None,
                sold_at: now,
                sale_price: None,
                sale_confirmed_at: None,
                sale_declined_at: None,
                sale_buyer_history: text(&case["after"]),
                sale_confirm_prompted_at: None,
            };
            let got = json!({
                "serialized": serialize_buyer_history(&parse_buyer_history(history)),
                "state": sale_state(&f),
                "entry": buyer_history_entry(history, "B").is_some(),
                "respond": reason(can_respond_to_sale(actor, seller, &f, now)),
                "yes": buyer_response_patch(BuyerAnswer::Yes, now, &f),
                "no": buyer_response_patch(BuyerAnswer::No, now, &f),
                "anchor": confirm_window_anchor(&f),
                "guidance": sale_price_for_guidance(&f),
                "shown": confirm_prompt_price(&f),
                "review": may_review_deal(&f, viewer, case["offer"].as_bool().unwrap()),
                "mark": reason(can_mark_sold(actor, seller, f.compliance_status.as_deref())),
                "name": reason(can_name_buyer(viewer.unwrap_or("B"), seller, &conversations, &f)),
                "goods": is_goods_sale(case["type"].as_str(), case["cat"].as_str()),
                "asks": mark_sold_asks(&patch, case["before"].as_str()),
            });
            same(&got, &case["out"], &case);
            compared += 1;
        }
        assert!(compared >= 200);
    }

    #[test]
    fn marks_sold_as_typescript() {
        let files = [
            include_str!("../tests/fixtures/shared-lib-59_mark_0.jsonl"),
            include_str!("../tests/fixtures/shared-lib-59_mark_1.jsonl"),
            include_str!("../tests/fixtures/shared-lib-59_mark_2.jsonl"),
            include_str!("../tests/fixtures/shared-lib-59_mark_3.jsonl"),
        ];
        let (mut compared, mut patches, mut refused) = (0, 0, std::collections::HashSet::new());
        for case in lines(&files) {
            let (input, c) = (&case["input"], &case["ctx"]);
            let input = MarkSoldInput {
                channel: text(&input["channel"]),
                buyer_profile_id: text(&input["buyerProfileId"]),
                platform: text(&input["platform"]),
                sale_price: input["salePrice"].as_f64(),
            };
            let ctx = MarkSoldContext {
                actor_profile_id: text(&c["actorProfileId"]),
                seller_profile_id: text(&c["sellerProfileId"]),
                compliance_status: text(&c["complianceStatus"]),
                asking_price: c["askingPrice"].as_f64(),
                conversation_buyer_profile_ids: serde_json::from_value(
                    c["conversationBuyerProfileIds"].clone(),
                )
                .unwrap(),
                facts: facts(&c["facts"]),
                now: time(&c["now"]).unwrap(),
            };
            match validate_mark_sold(&input, &ctx) {
                Ok(patch) => {
                    same(&patch, &case["out"], &case);
                    patches += 1;
                }
                Err(why) => {
                    assert_eq!(Some(why.as_str()), case["out"].as_str(), "{case}");
                    refused.insert(why);
                }
            }
            compared += 1;
        }
        assert!(
            compared >= 300 && patches >= 40 && refused.len() >= 8,
            "{compared} {patches} {refused:?}"
        );
    }

    #[test]
    fn prices_as_typescript() {
        let mut compared = 0;
        for case in lines(&[include_str!("../tests/fixtures/shared-lib-59_price.jsonl")]) {
            let got = match normalize_sale_price(case[0].get(0), case[1].as_f64()) {
                PriceInput::NotSaid => Value::Null,
                PriceInput::Invalid => json!("invalid"),
                PriceInput::Price(price) => json!(price),
            };
            same(&got, &case[2], &case);
            compared += 1;
        }
        assert!(compared > 300);
        assert_eq!(price_of(f64::NAN, None), PriceInput::Invalid);
        assert_eq!(price_of(f64::INFINITY, None), PriceInput::Invalid);
    }

    #[test]
    fn long_histories_as_typescript() {
        let mut compared = 0;
        for case in lines(&[include_str!("../tests/fixtures/shared-lib-59_long.jsonl")]) {
            let (n, every): (u32, u32) = serde_json::from_value(json!([case[0], case[1]])).unwrap();
            let entries: Vec<BuyerHistoryEntry> = (0..n)
                .map(|k| BuyerHistoryEntry {
                    id: format!("u{k}"),
                    asked_at: f64::from(k),
                    asked_price: None,
                    asks: None,
                    declined_at: (every != 0 && k % every == 0).then(|| f64::from(k)),
                })
                .collect();
            assert_eq!(
                serialize_buyer_history(&entries).as_deref(),
                case[2].as_str(),
                "{n} {every}"
            );
            compared += 1;
        }
        assert_eq!(compared, 9);
    }

    /// serde_json refuses the whole text where JavaScript reads it; only a row written by hand can hold one.
    #[test]
    fn a_number_beyond_a_double_is_an_empty_history() {
        assert!(parse_buyer_history(Some(r#"[{"i":"B","a":1},{"i":"C","a":1e999}]"#)).is_empty());
    }
}
