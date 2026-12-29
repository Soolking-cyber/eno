//! `src/lib/service-deal.ts`; unit `shared:lib#52`, note `shared-lib-52.md`.
//!
//! The rules of a review after a confirmed rental, lesson, service or purchase. The seller confirms in the chat, then the buyer may
//! review. Nothing here reads a clock or a table: the caller brings both. Who asks is judged before what state the deal is in, so a
//! stranger learns nothing.
//!
//! The browser uses the TypeScript file, so both stay and must say the same.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbError;
use eno_db::DbTime;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use crate::trade_loop::is_goods_sale;

const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 86_400_000;

/// Text and offer messages the buyer must have written in the thread.
pub const MIN_BUYER_MESSAGES: i64 = 2;
pub const MIN_SELLER_MESSAGES: i64 = 1;
/// A younger account cannot be confirmed, unless its phone is verified.
pub const MIN_BUYER_ACCOUNT_DAYS: i64 = 7;
/// Over the whole life of a conversation.
pub const MAX_CONFIRMS_PER_THREAD: i32 = 2;
/// In any 24 hours.
pub const DAILY_CONFIRMS_PER_SELLER: i64 = 20;
pub const REVIEW_WINDOW_DAYS: i64 = 30;
/// The seller may undo for this long, and the buyer may review only afterwards: the two never overlap.
pub const WITHDRAW_WINDOW_MINUTES: i64 = 10;
/// So many buyers' denials within the window put a silent note before the admins.
pub const DECLINE_FLAG_THRESHOLD: i64 = 3;
pub const DECLINE_FLAG_WINDOW_DAYS: i64 = 90;

/// What the licence check leaves on a listing it holds back.
pub const LICENCE_HELD_NOTE: &str = "licence:held";
const TAKEN_DOWN: &str = "taken_down";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceDealDenyReason {
    NotSeller,
    BuyerIsSeller,
    NotReviewable,
    Blocked,
    AlreadyReviewed,
    DealDeclined,
    ConfirmBudgetSpent,
    TooFewMessages,
    /// Says nothing about the buyer's account, neither its age nor its phone nor a suspension.
    NotYetConfirmable,
    ConfirmCap,
    NotConfirmed,
    WithdrawWindowClosed,
    NotTheBuyer,
    DealWithdrawn,
    ReviewNotOpen,
    ReviewWindowClosed,
    ListingUnavailable,
    AlreadyConfirmed,
}

impl ServiceDealDenyReason {
    /// The code as clients read it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotSeller => "not_seller",
            Self::BuyerIsSeller => "buyer_is_seller",
            Self::NotReviewable => "not_reviewable",
            Self::Blocked => "blocked",
            Self::AlreadyReviewed => "already_reviewed",
            Self::DealDeclined => "deal_declined",
            Self::ConfirmBudgetSpent => "confirm_budget_spent",
            Self::TooFewMessages => "too_few_messages",
            Self::NotYetConfirmable => "not_yet_confirmable",
            Self::ConfirmCap => "confirm_cap",
            Self::NotConfirmed => "not_confirmed",
            Self::WithdrawWindowClosed => "withdraw_window_closed",
            Self::NotTheBuyer => "not_the_buyer",
            Self::DealWithdrawn => "deal_withdrawn",
            Self::ReviewNotOpen => "review_not_open",
            Self::ReviewWindowClosed => "review_window_closed",
            Self::ListingUnavailable => "listing_unavailable",
            Self::AlreadyConfirmed => "already_confirmed",
        }
    }
}

/// `DealConfirmation` as the rules read it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DealRow {
    pub listing_id: String,
    pub seller_id: String,
    pub seller_profile_id: String,
    pub buyer_profile_id: String,
    pub kind: String,
    pub confirmed_at: Option<DbTime>,
    pub revoked_at: Option<DbTime>,
    pub declined_at: Option<DbTime>,
    pub confirm_count: i64,
    pub review_id: Option<String>,
    /// For a request that waits: when the buyer asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<DbTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DealKind {
    Rental,
    Lesson,
    Service,
    /// Goods the buyer says were bought. Its review counts as one of a named sale.
    Purchase,
}

impl DealKind {
    /// `DEAL_KINDS`.
    pub const ALL: [Self; 4] = [Self::Rental, Self::Lesson, Self::Service, Self::Purchase];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rental => "rental",
            Self::Lesson => "lesson",
            Self::Service => "service",
            Self::Purchase => "purchase",
        }
    }

    /// `isDealKind`.
    #[must_use]
    pub fn parse(kind: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == kind)
    }
}

/// `Review.basis`. Every one of them is no trust input and is never called "verified".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewBasis {
    Rental,
    Lesson,
    Service,
    Chat,
}

impl ReviewBasis {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rental => "rental",
            Self::Lesson => "lesson",
            Self::Service => "service",
            Self::Chat => "chat",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DealState {
    None,
    Confirmed,
    Reviewed,
    Declined,
}

impl DealState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Confirmed => "confirmed",
            Self::Reviewed => "reviewed",
            Self::Declined => "declined",
        }
    }
}

/// An empty text is as good as none.
fn named(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

/// What a review of such a deal is stored with: `None` for a purchase.
#[must_use]
pub const fn review_basis_for_deal(k: DealKind) -> Option<ReviewBasis> {
    match k {
        DealKind::Rental => Some(ReviewBasis::Rental),
        DealKind::Lesson => Some(ReviewBasis::Lesson),
        DealKind::Service => Some(ReviewBasis::Service),
        DealKind::Purchase => None,
    }
}

/// Rental, lesson or service; `None` for goods, a wanted post, a job and an event.
#[must_use]
pub fn service_deal_kind(listing_type: Option<&str>, category: Option<&str>) -> Option<DealKind> {
    match (named(listing_type), category) {
        (Some("wanted" | "job" | "event"), _) => None,
        (Some("teacher"), _) => Some(DealKind::Lesson),
        (Some("service"), _) => Some(DealKind::Service),
        (Some("rent"), _) | (_, Some("rentals")) => Some(DealKind::Rental),
        _ => None,
    }
}

/// The listing a thread is about.
#[derive(Clone, Copy, Debug, Default)]
pub struct DealListing<'a> {
    pub listing_type: Option<&'a str>,
    pub category_slug: Option<&'a str>,
    pub compliance_status: Option<&'a str>,
    /// `None` when the caller did not read it, which closes nothing.
    pub verified: Option<bool>,
    pub verification_notes: Option<&'a str>,
    /// Bought at the partner's, never through eno.
    pub affiliate_url: Option<&'a str>,
}

#[derive(Clone, Copy, Debug)]
pub struct DealScope<'a> {
    pub listing: Option<DealListing<'a>>,
    /// Only "listing" is an ordinary thread.
    pub thread_kind: Option<&'a str>,
    /// The seller is one of eno's own desks.
    pub eno_desk: bool,
}

/// The kind of deal this thread can carry.
#[must_use]
pub fn deal_in_scope(s: &DealScope<'_>) -> Option<DealKind> {
    let listing = s.listing?;
    if s.thread_kind != Some("listing")
        || s.eno_desk
        || listing.compliance_status == Some(TAKEN_DOWN)
        || listing.verified == Some(false)
        || listing.verification_notes == Some(LICENCE_HELD_NOTE)
    {
        return None;
    }
    service_deal_kind(listing.listing_type, listing.category_slug).or_else(|| {
        let bought_here = named(listing.affiliate_url).is_none();
        (bought_here && is_goods_sale(listing.listing_type, listing.category_slug))
            .then_some(DealKind::Purchase)
    })
}

/// The buyer asked and the seller has not answered.
#[must_use]
pub fn deal_requested(d: Option<&DealRow>) -> bool {
    d.is_some_and(|d| {
        d.confirmed_at.is_none()
            && d.revoked_at.is_none()
            && d.declined_at.is_none()
            && named(d.review_id.as_deref()).is_none()
    })
}

/// `thread_has_review`: any review of this thread, also one that came from an offer.
#[must_use]
pub fn deal_state(d: Option<&DealRow>, thread_has_review: bool) -> DealState {
    if thread_has_review || d.is_some_and(|d| named(d.review_id.as_deref()).is_some()) {
        return DealState::Reviewed;
    }
    match d {
        Some(d) if d.declined_at.is_some() => DealState::Declined,
        Some(d) if d.confirmed_at.is_some() && d.revoked_at.is_none() => DealState::Confirmed,
        _ => DealState::None,
    }
}

/// A declined deal has none left.
#[must_use]
pub fn confirms_left(d: Option<&DealRow>) -> i64 {
    let max = i64::from(MAX_CONFIRMS_PER_THREAD);
    match d {
        None => max,
        Some(d) if d.declined_at.is_some() => 0,
        Some(d) => max.saturating_sub(d.confirm_count).max(0),
    }
}

fn plus(time: DbTime, millis: i64) -> DbTime {
    DbTime::from_millis(time.millis().saturating_add(millis)).unwrap_or(time)
}

/// The undo is open while `confirmed_at` is after this instant, the review once it is not. The routes' own statements compare with it too.
#[must_use]
pub fn undo_cutoff(now: DbTime) -> DbTime {
    plus(now, -WITHDRAW_WINDOW_MINUTES * MINUTE_MS)
}

/// The thread's seller and the owner of the shop, in one person. An unclaimed shop has no seller who could confirm.
fn is_the_seller(actor: Option<&str>, thread_seller: Option<&str>, owner: Option<&str>) -> bool {
    named(actor).is_some() && actor == thread_seller && actor == owner
}

/// Text and offer messages in this thread that were not recalled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageCounts {
    pub buyer: i64,
    pub seller: i64,
}

/// What nobody else is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuyerAccount {
    pub created_at: DbTime,
    /// By eno's own phone flow, never the phone number of the profile.
    pub phone_verified: bool,
    pub suspended: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ConfirmContext<'a> {
    pub actor_profile_id: Option<&'a str>,
    pub thread_seller_profile_id: Option<&'a str>,
    pub buyer_profile_id: &'a str,
    pub seller_owner_id: Option<&'a str>,
    /// Of [`deal_in_scope`]; a purchase only once the buyer has asked.
    pub kind: Option<DealKind>,
    /// Either way between the two.
    pub blocked: bool,
    pub deal: Option<&'a DealRow>,
    pub thread_has_review: bool,
    pub messages: MessageCounts,
    pub buyer: BuyerAccount,
    pub confirms_last_24h: i64,
    pub now: DbTime,
}

#[derive(Clone, Copy, Debug)]
pub struct RequestContext<'a> {
    pub actor_profile_id: Option<&'a str>,
    pub buyer_profile_id: &'a str,
    pub thread_seller_profile_id: Option<&'a str>,
    pub seller_owner_id: Option<&'a str>,
    pub kind: Option<DealKind>,
    pub blocked: bool,
    pub deal: Option<&'a DealRow>,
    pub thread_has_review: bool,
    pub messages: MessageCounts,
    pub buyer: BuyerAccount,
    pub now: DbTime,
}

#[derive(Clone, Copy, Debug)]
pub struct WithdrawContext<'a> {
    pub actor_profile_id: Option<&'a str>,
    pub thread_seller_profile_id: Option<&'a str>,
    pub seller_owner_id: Option<&'a str>,
    pub blocked: bool,
    pub deal: Option<&'a DealRow>,
    pub thread_has_review: bool,
    pub now: DbTime,
}

/// Allowed. `true`: it already stands, so there is nothing to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Noop(pub bool);

/// The bar a confirmation and a request share.
fn thresholds(
    deal: Option<&DealRow>,
    messages: MessageCounts,
    buyer: BuyerAccount,
    now: DbTime,
) -> Result<(), ServiceDealDenyReason> {
    if confirms_left(deal) <= 0 {
        return Err(ServiceDealDenyReason::ConfirmBudgetSpent);
    }
    if messages.buyer < MIN_BUYER_MESSAGES || messages.seller < MIN_SELLER_MESSAGES {
        return Err(ServiceDealDenyReason::TooFewMessages);
    }
    let age = now.millis() - buyer.created_at.millis();
    let too_young = !buyer.phone_verified && age < MIN_BUYER_ACCOUNT_DAYS * DAY_MS;
    if buyer.suspended || too_young {
        return Err(ServiceDealDenyReason::NotYetConfirmable);
    }
    Ok(())
}

/// May the seller confirm this deal now?
///
/// # Errors
/// The reason it may not.
pub fn can_confirm_deal(c: &ConfirmContext<'_>) -> Result<Noop, ServiceDealDenyReason> {
    if !is_the_seller(
        c.actor_profile_id,
        c.thread_seller_profile_id,
        c.seller_owner_id,
    ) {
        return Err(ServiceDealDenyReason::NotSeller);
    }
    if c.actor_profile_id == Some(c.buyer_profile_id) {
        return Err(ServiceDealDenyReason::BuyerIsSeller);
    }
    if c.kind.is_none() {
        return Err(ServiceDealDenyReason::NotReviewable);
    }
    if c.blocked {
        return Err(ServiceDealDenyReason::Blocked);
    }
    match deal_state(c.deal, c.thread_has_review) {
        DealState::Reviewed => return Err(ServiceDealDenyReason::AlreadyReviewed),
        DealState::Declined => return Err(ServiceDealDenyReason::DealDeclined),
        DealState::Confirmed => return Ok(Noop(true)),
        DealState::None => {}
    }
    thresholds(c.deal, c.messages, c.buyer, c.now)?;
    if c.confirms_last_24h >= DAILY_CONFIRMS_PER_SELLER {
        return Err(ServiceDealDenyReason::ConfirmCap);
    }
    Ok(Noop(false))
}

/// May the buyer ask the seller to confirm? One request waits at a time, and one the seller could not confirm is refused here.
///
/// # Errors
/// The reason it may not.
pub fn can_request_deal(c: &RequestContext<'_>) -> Result<Noop, ServiceDealDenyReason> {
    let actor = named(c.actor_profile_id);
    if actor != Some(c.buyer_profile_id) {
        return Err(ServiceDealDenyReason::NotTheBuyer);
    }
    let seller = named(c.thread_seller_profile_id);
    if seller.is_none() || seller != c.seller_owner_id {
        return Err(ServiceDealDenyReason::NotReviewable);
    }
    if seller == actor {
        return Err(ServiceDealDenyReason::BuyerIsSeller);
    }
    if c.kind.is_none() {
        return Err(ServiceDealDenyReason::NotReviewable);
    }
    if c.blocked {
        return Err(ServiceDealDenyReason::Blocked);
    }
    match deal_state(c.deal, c.thread_has_review) {
        DealState::Reviewed => return Err(ServiceDealDenyReason::AlreadyReviewed),
        DealState::Declined => return Err(ServiceDealDenyReason::DealDeclined),
        DealState::Confirmed => return Err(ServiceDealDenyReason::AlreadyConfirmed),
        DealState::None => {}
    }
    if deal_requested(c.deal) {
        return Ok(Noop(true));
    }
    thresholds(c.deal, c.messages, c.buyer, c.now)?;
    Ok(Noop(false))
}

/// When the seller's undo closes; `None` when there is none.
#[must_use]
pub fn withdraw_until(d: Option<&DealRow>, thread_has_review: bool, now: DbTime) -> Option<DbTime> {
    if deal_state(d, thread_has_review) != DealState::Confirmed {
        return None;
    }
    d?.confirmed_at
        .filter(|confirmed| *confirmed > undo_cutoff(now))
        .map(|confirmed| plus(confirmed, WITHDRAW_WINDOW_MINUTES * MINUTE_MS))
}

/// May the seller undo the confirmation now?
///
/// # Errors
/// The reason it may not.
pub fn can_withdraw_deal(c: &WithdrawContext<'_>) -> Result<(), ServiceDealDenyReason> {
    if !is_the_seller(
        c.actor_profile_id,
        c.thread_seller_profile_id,
        c.seller_owner_id,
    ) {
        return Err(ServiceDealDenyReason::NotSeller);
    }
    if c.blocked {
        return Err(ServiceDealDenyReason::Blocked);
    }
    match deal_state(c.deal, c.thread_has_review) {
        DealState::Reviewed => return Err(ServiceDealDenyReason::AlreadyReviewed),
        DealState::Declined => return Err(ServiceDealDenyReason::DealDeclined),
        DealState::None => return Err(ServiceDealDenyReason::NotConfirmed),
        DealState::Confirmed => {}
    }
    withdraw_until(c.deal, c.thread_has_review, c.now)
        .map(|_| ())
        .ok_or(ServiceDealDenyReason::WithdrawWindowClosed)
}

/// May this viewer review the seller for this deal? The row decides: what the listing is today does not matter, except a take-down.
///
/// `listing_seller` and `compliance` are those of the deal's own listing.
///
/// # Errors
/// The reason it may not.
pub fn may_review_service_deal(
    d: Option<&DealRow>,
    viewer: Option<&str>,
    listing_seller: &str,
    compliance: Option<&str>,
    now: DbTime,
) -> Result<(), ServiceDealDenyReason> {
    let deal = d
        .filter(|d| {
            named(viewer) == Some(d.buyer_profile_id.as_str()) && d.seller_id == listing_seller
        })
        .ok_or(ServiceDealDenyReason::NotTheBuyer)?;
    if compliance == Some(TAKEN_DOWN) {
        return Err(ServiceDealDenyReason::ListingUnavailable);
    }
    if named(deal.review_id.as_deref()).is_some() {
        return Err(ServiceDealDenyReason::AlreadyReviewed);
    }
    if deal.declined_at.is_some() {
        return Err(ServiceDealDenyReason::DealDeclined);
    }
    if deal.revoked_at.is_some() {
        return Err(ServiceDealDenyReason::DealWithdrawn);
    }
    let confirmed = deal
        .confirmed_at
        .ok_or(ServiceDealDenyReason::NotConfirmed)?;
    if confirmed > undo_cutoff(now) {
        return Err(ServiceDealDenyReason::ReviewNotOpen);
    }
    if now.millis() - confirmed.millis() > REVIEW_WINDOW_DAYS * DAY_MS {
        return Err(ServiceDealDenyReason::ReviewWindowClosed);
    }
    Ok(())
}

/// `n`: how many of a seller's deals buyers denied within [`DECLINE_FLAG_WINDOW_DAYS`].
#[must_use]
pub const fn declines_warrant_flag(n: i64) -> bool {
    n >= DECLINE_FLAG_THRESHOLD
}

/// A line the server writes into the thread, in both languages, and what a reader of one language sees of it.
struct Line {
    stored: &'static str,
    vi: &'static str,
    en: &'static str,
}

macro_rules! line {
    ($mark:literal, $vi:literal, $en:literal) => {
        Line {
            stored: concat!($mark, " ", $vi, " · ", $en),
            vi: concat!($mark, " ", $vi),
            en: concat!($mark, " ", $en),
        }
    };
}

const fn confirmed_line(k: DealKind) -> Line {
    match k {
        DealKind::Rental => line!("✅", "Đã xác nhận cho thuê", "Rental confirmed"),
        DealKind::Lesson => line!("✅", "Đã xác nhận buổi học", "Lesson confirmed"),
        DealKind::Service => line!("✅", "Đã xác nhận dịch vụ", "Service confirmed"),
        DealKind::Purchase => line!("✅", "Đã xác nhận mua bán", "Purchase confirmed"),
    }
}

const fn requested_line(k: DealKind) -> Line {
    match k {
        DealKind::Rental => line!(
            "🙋",
            "Tôi đã thuê — vui lòng xác nhận",
            "I rented this — please confirm"
        ),
        DealKind::Lesson => line!(
            "🙋",
            "Tôi đã học — vui lòng xác nhận",
            "I had a lesson — please confirm"
        ),
        DealKind::Service => line!(
            "🙋",
            "Tôi đã dùng dịch vụ — vui lòng xác nhận",
            "I used this service — please confirm"
        ),
        DealKind::Purchase => line!(
            "🙋",
            "Tôi đã mua — vui lòng xác nhận",
            "I bought this — please confirm"
        ),
    }
}

const WITHDRAWN: Line = line!(
    "\u{21a9}\u{fe0f}",
    "Đã rút lại xác nhận",
    "Confirmation withdrawn"
);

/// The stored body of a `deal_withdrawn` message.
pub const DEAL_WITHDRAWN_LINE: &str = WITHDRAWN.stored;

/// The stored body of a `deal_confirmed` message.
#[must_use]
pub const fn deal_confirmed_line(k: DealKind) -> &'static str {
    confirmed_line(k).stored
}

/// The stored body of a `deal_requested` message, the only one the buyer writes.
#[must_use]
pub const fn deal_requested_line(k: DealKind) -> &'static str {
    requested_line(k).stored
}

#[must_use]
pub fn is_deal_line_kind(kind: Option<&str>) -> bool {
    matches!(
        kind,
        Some("deal_confirmed" | "deal_withdrawn" | "deal_requested")
    )
}

/// A deal line in the reader's language: Vietnamese, or English for everyone else. Any other text comes back as it is, also one a person
/// typed to look like a line.
#[must_use]
pub fn localize_deal_line(text: &str, vi: bool) -> &str {
    DealKind::ALL
        .into_iter()
        .flat_map(|k| [confirmed_line(k), requested_line(k)])
        .chain([WITHDRAWN])
        .find(|line| line.stored == text)
        .map_or(text, |line| if vi { line.vi } else { line.en })
}

/// `Review.basis` as it is stored. Any other word is `None`, also "purchase".
#[must_use]
pub fn review_basis(v: Option<&str>) -> Option<ReviewBasis> {
    match v? {
        "rental" => Some(ReviewBasis::Rental),
        "lesson" => Some(ReviewBasis::Lesson),
        "service" => Some(ReviewBasis::Service),
        "chat" => Some(ReviewBasis::Chat),
        _ => None,
    }
}

/// `verified` of a review as the JSON API sends it: the shipped apps print "Verified" for it, which a review with a basis is not.
#[must_use]
pub fn api_verified(verified: bool, basis: Option<&str>) -> bool {
    verified && review_basis(basis).is_none()
}

/// [`api_verified`] over an answer with a list of `reviews`; any other value comes back as it is.
#[must_use]
pub fn api_reviews_payload(mut payload: Value) -> Value {
    let rows = payload.get_mut("reviews").and_then(Value::as_array_mut);
    for row in rows.into_iter().flatten() {
        if let Value::Object(row) = row
            && review_basis(row.get("basis").and_then(Value::as_str)).is_some()
        {
            row.insert("verified".to_owned(), Value::Bool(false));
        }
    }
    payload
}

/// The table or the column has not reached this database.
#[must_use]
pub fn is_missing_relation(e: &DbError) -> bool {
    matches!(e.sqlstate().as_deref(), Some("42P01" | "42703"))
}

#[cfg(test)]
#[path = "service_deal_tests.rs"]
mod tests;
