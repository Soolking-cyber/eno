//! `src/lib/ads/book.ts`; unit `shared:lib/ads#2`, note `shared-lib_ads-2.md`.
//!
//! Booking a paid ad: the one path of `POST /api/v1/ads` and of the tool `promote_listing`. In this order: a payment seen before answers
//! with its own row; the payload is our offer; the target may be advertised; the facilitator verifies; the row is written as `pending`
//! with the whole authorization; the facilitator settles; the row becomes `active`.
//!
//! ⛔ A settlement whose answer is lost is never shown and never forgotten: the row stays `unknown` until the chain decides
//! ([`reconcile_ad`]). ⛔ An `unknown` row is only looked up, never sent again: its buyer was told that it failed.
#![warn(unused, clippy::all, clippy::todo)]

use std::{borrow::Cow, fmt, time::Duration};

use aws_lc_rs::digest::{SHA256, digest};
use eno_base::log::ErrorInfo;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbErrorKind, DbTime, LockKey, cuid, sqlx};
use eno_listings::feed_query::FeedError;
use js_compat::{number, text, value};
use serde::Serialize;
use serde_json::{Map, Value, json};

#[cfg(not(test))]
use self::shown_in_feed as in_feed;
use crate::{
    bank::BANK_VIA,
    bank_periods::{BANK_AWAITING, BANK_CANCELLED},
    creative_gate::{CREATIVE_ADS_NOT_OPEN, creative_ads_allowed},
    currency::AdCurrency,
    reasons::{CREATIVE_REMOVED_PAID, UNPAID_CANCELLED, UNPAID_EXPIRED},
    x402_chain::{
        ChainError, ChainPayment, ChainTarget, Lookup, authorization_used,
        find_authorization_payment,
    },
    x402_config::{AD_WEEK_HOURS, Extra, X402Config, ad_requirements},
    x402_facilitator::{SettleOutcome, VerifyOutcome, facilitator_settle, facilitator_verify},
    x402_wire::{PaymentRequirements, SettlementResponse, check_payload, parse_payload},
};
#[cfg(not(test))]
use crate::{currency::ad_currency, review_jev::review_counts_here};
#[cfg(not(test))]
use eno_base::log::{log_error, log_warn};
// ⚠️ `ad_currency` (shared:lib/ads#3) and `review_counts_here` (shared:lib/ads#4) have stand-ins in the tests only while those units have
// no bodies. The log is caught there for good, and most scenarios keep a simpler `in_feed`.
#[cfg(test)]
use tests::stand_in::{ad_currency, in_feed, log_error, log_warn, review_counts_here};

/// Aisles whose shops need a licence that eno checks by hand.
pub const AD_EXCLUDED_SUBCATEGORIES: [&str; 2] = ["visa-legal", "legal-permits"];
/// The longest creative ad sold over x402. An order by bank transfer has its period's length.
pub const AD_CREATIVE_MAX_HOURS: u32 = AD_WEEK_HOURS;

const DAY_MS: i64 = 86_400_000;
/// How long an approval can be booked on; then the creative is reviewed again.
const APPROVAL_VALID_MS: i64 = 7 * DAY_MS;
/// After `validBefore`, before an authorization that the chain never saw counts as unpaid: the last block can lag.
const EXPIRY_GRACE_S: f64 = 600.0;
/// A `pending` row nobody touched for this long belongs to a request that died.
const STALE_PENDING_MS: i64 = 60_000;
/// How long a used authorization without its transfer is looked for before a person has to.
const REVIEW_AFTER_MS: i64 = 7 * DAY_MS;
const ACTIVATE_TRIES: u32 = 3;

const PENDING: &str = "pending";
const UNKNOWN: &str = "unknown";
const ACTIVE: &str = "active";
const REVIEW: &str = "review";
const FAILED: &str = "failed";
/// The outcome is not known yet.
const OPEN: &[&str] = &[PENDING, UNKNOWN];

/// A row of `"ListingAd"`.
#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct AdRow {
    pub id: String,
    pub listing_id: Option<String>,
    pub creative_id: Option<String>,
    pub seller_id: String,
    pub booked_by_key_id: String,
    pub via: String,
    pub status: String,
    pub starts_at: Option<DbTime>,
    pub ends_at: Option<DbTime>,
    pub duration_sec: i32,
    /// In the row's own currency: see [`crate::currency`].
    pub amount: String,
    pub asset: String,
    pub network: String,
    pub pay_to: String,
    pub payment_id: String,
    pub auth_from: String,
    pub auth_nonce: String,
    pub auth_valid_before: String,
    pub signature: String,
    pub payload_json: Value,
    pub tx_hash: Option<String>,
    pub settlement_json: Option<Value>,
    pub fail_reason: Option<String>,
    pub impressions: i32,
    pub clicks: i32,
    pub created_at: DbTime,
    pub updated_at: DbTime,
}

/// With the signature in it, anybody can carry out the payment.
impl fmt::Debug for AdRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AdRow")
            .field("id", &self.id)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

macro_rules! ad_columns {
    () => {
        r#"id, "listingId", "creativeId", "sellerId", "bookedByKeyId", via, status, "startsAt", "endsAt", "durationSec", amount, asset, network, "payTo", "paymentId", "authFrom", "authNonce", "authValidBefore", signature, "payloadJson", "txHash", "settlementJson", "failReason", impressions, clicks, "createdAt", "updatedAt""#
    };
}
macro_rules! select_ad {
    ($rest:literal) => {
        concat!("SELECT ", ad_columns!(), r#" FROM "ListingAd" "#, $rest)
    };
}
const AD_BY_ID: &str = select_ad!("WHERE id = $1");

/// What an ad advertises.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdTarget {
    Listing(String),
    Creative(String),
}

impl AdTarget {
    /// Of a row's or a request's two fields, where "" is as good as none: the listing goes first.
    fn of(listing_id: Option<String>, creative_id: Option<String>) -> Option<Self> {
        let named = |id: Option<String>| id.filter(|id| !id.is_empty());
        named(listing_id)
            .map(Self::Listing)
            .or_else(|| named(creative_id).map(Self::Creative))
    }

    /// As the two columns.
    fn columns(&self) -> (Option<&str>, Option<&str>) {
        match self {
            Self::Listing(id) => (Some(id), None),
            Self::Creative(id) => (None, Some(id)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub status: u16,
    pub code: &'static str,
    pub message: Cow<'static, str>,
}

impl Refusal {
    const fn new(status: u16, code: &'static str, message: &'static str) -> Self {
        Self {
            status,
            code,
            message: Cow::Borrowed(message),
        }
    }
}

#[derive(Clone, Debug)]
pub enum BookResult {
    Booked {
        ad: AdRow,
        settlement: Settlement,
        /// The payment was already used, for this same ad.
        replay: bool,
    },
    /// The money may have moved; the chain decides.
    Pending {
        ad: AdRow,
    },
    PaymentInvalid {
        reason: String,
    },
    PaymentFailed {
        reason: String,
        settlement: Option<Settlement>,
    },
    Refused(Refusal),
    /// Nothing was charged.
    Unavailable {
        message: &'static str,
    },
}

/// The facilitator's answer. A stored one has the key order that `jsonb` gives it, and the header `PAYMENT-RESPONSE` shows that.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Settlement {
    Fresh(SettlementResponse),
    Stored(Value),
}

#[derive(Debug)]
pub enum AdError {
    Db(DbError),
    Feed(FeedError),
    Other(String),
}

impl fmt::Display for AdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => error.fmt(f),
            Self::Feed(error) => write!(f, "the filter of the feed: {error}"),
            Self::Other(said) => f.write_str(said),
        }
    }
}

impl std::error::Error for AdError {}

impl std::convert::From<DbError> for AdError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl std::convert::From<sqlx::Error> for AdError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

impl std::convert::From<ChainError> for AdError {
    fn from(error: ChainError) -> Self {
        Self::Other(error.to_string())
    }
}

/// An error that carries no more than its words.
fn info(message: impl fmt::Display) -> ErrorInfo {
    ErrorInfo {
        name: Some("Error".to_owned()),
        message: message.to_string(),
        stack: None,
    }
}

fn context<const N: usize>(fields: [(&str, &str); N]) -> Map<String, Value> {
    fields
        .into_iter()
        .map(|(name, value)| (name.to_owned(), Value::from(value)))
        .collect()
}

/// The lock that the activations of one target take, in both apps.
#[must_use]
pub fn ad_lock_key(t: &AdTarget) -> LockKey {
    LockKey::text(match t {
        AdTarget::Listing(id) => format!("listing-ad:{id}"),
        AdTarget::Creative(id) => format!("creative-ad:{id}"),
    })
}

/// A refusal to settle that the buyer hears as one: a code of the facilitator's own check, or the call itself refused. Any other is "not
/// known". The row stays open either way.
fn settled_before_broadcast(reason: &str) -> bool {
    const CODES: [&str; 10] = [
        "insufficient_funds",
        "invalid_network",
        "invalid_payload",
        "invalid_payment_requirements",
        "invalid_scheme",
        "unsupported_scheme",
        "invalid_x402_version",
        "settle answered 401",
        "settle answered 403",
        "settle answered 429",
    ];
    let word = |rest: &str| {
        !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    CODES.contains(&reason) || reason.strip_prefix("invalid_exact_evm_").is_some_and(word)
}

/// One signed authorization has one id, whatever the capitals in it.
fn payment_id_of(network: &str, asset: &str, from: &str, nonce: &str) -> String {
    let parts = [network, asset, from, nonce].map(text::to_lower_case);
    let hash = digest(&SHA256, parts.join("|").as_bytes());
    hash.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// `^[A-Za-z0-9_-]{1,64}$`
fn is_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

const SHOP_REQUIRED: Refusal = Refusal::new(
    403,
    "shop_required",
    "Ads are bought by a shop: connect with a shop account.",
);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdListing {
    pub id: String,
    pub title: String,
    pub category_slug: String,
    pub subcategory_slug: Option<String>,
}

#[derive(sqlx::FromRow)]
struct ListingFacts {
    id: String,
    title: String,
    seller: Option<String>,
    subcategory: Option<String>,
    category: String,
}

/// The shop's own listing, live in the public feed of its category, and in no aisle that is held for a licence.
///
/// # Errors
/// Those of the database and of the feed's filter.
pub async fn check_ad_listing(
    cx: &Cx,
    listing_id: &str,
    seller_id: &str,
) -> Result<Result<AdListing, Refusal>, AdError> {
    if seller_id.is_empty() {
        return Ok(Err(SHOP_REQUIRED));
    }
    if !is_id(listing_id) {
        let message = "listingId is not a listing id.";
        return Ok(Err(Refusal::new(400, "invalid_input", message)));
    }
    let row: Option<ListingFacts> = sqlx::query_as(
        r#"SELECT l.id, l.title, l."sellerId" AS seller, l."subcategorySlug" AS subcategory, c.slug AS category
           FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" WHERE l.id = $1"#,
    )
    .bind(listing_id)
    .fetch_optional(&cx.db)
    .await?;
    let Some(row) = row.filter(|row| row.seller.as_deref() == Some(seller_id)) else {
        let message = "Listing not found in this shop.";
        return Ok(Err(Refusal::new(404, "not_found", message)));
    };
    let aisle = row.subcategory.as_deref();
    if aisle.is_some_and(|slug| AD_EXCLUDED_SUBCATEGORIES.contains(&slug)) {
        let message = "Listings in this aisle cannot be advertised.";
        return Ok(Err(Refusal::new(403, "ads_not_allowed", message)));
    }
    if !in_feed(cx, &row.category, &row.id).await? {
        let message = "Only a live, public listing can be advertised. Publish it first.";
        return Ok(Err(Refusal::new(403, "not_public", message)));
    }
    Ok(Ok(AdListing {
        id: row.id,
        title: row.title,
        category_slug: row.category,
        subcategory_slug: row.subcategory,
    }))
}

/// Whether the public feed of the category shows the listing: the feed's own filter decides, hidden shops and the edition included.
async fn shown_in_feed(cx: &Cx, category: &str, id: &str) -> Result<bool, AdError> {
    use eno_base::edition::EditionConfig;
    use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
    use eno_core::edition_scope::EditionScope;
    use eno_listings::feed_query::{FeedOptions, Feeds};
    use js_compat::url::Query;

    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned));
    let edition = EditionScope::new(cx.db.clone(), &edition.map_err(AdError::Other)?);
    // One of its own remembers nothing: before a payment the listing is counted now, as in TypeScript.
    let feeds = Feeds::new(cx, edition);
    let mut params = Query::default();
    params.append("category", category);
    let options = FeedOptions::at(DbTime::now());
    let filters = feeds.build_feed_filters(None, &params, &options).await;
    let feed = filters.map_err(AdError::Feed)?.all();
    let this = ListingWhere::Is(Column::Id, Test::Equals(Scalar::Text(id.to_owned())));
    let shown = feeds
        .count_listings_cached(&ListingWhere::And(vec![feed, this]))
        .await;
    Ok(shown.map_err(AdError::Feed)? > 0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdCreativeRef {
    pub id: String,
    pub content_hash: String,
}

/// Whether an approval given under `review_model` counts on this server.
fn counts_here(cx: &Cx, review_model: &str) -> bool {
    let provisional = cx.config.get("AD_REVIEW_ALLOW_PROVISIONAL") == Some("1");
    review_counts_here(review_model, provisional)
}

/// The shop's own creative, approved within the last week by a review that counts here, and not removed by eno.
///
/// # Errors
/// Those of the database.
pub async fn check_ad_creative(
    cx: &Cx,
    creative_id: &str,
    seller_id: &str,
) -> Result<Result<AdCreativeRef, Refusal>, AdError> {
    #[derive(sqlx::FromRow)]
    #[sqlx(rename_all = "camelCase")]
    struct Creative {
        id: String,
        seller_id: String,
        status: String,
        content_hash: String,
        review_model: String,
        reviewed_at: DbTime,
    }

    if seller_id.is_empty() {
        return Ok(Err(SHOP_REQUIRED));
    }
    let row: Option<Creative> = if is_id(creative_id) {
        sqlx::query_as(
            r#"SELECT id, "sellerId", status, "contentHash", "reviewModel", "reviewedAt" FROM "AdCreative" WHERE id = $1"#,
        )
        .bind(creative_id)
        .fetch_optional(&cx.db)
        .await?
    } else {
        None
    };
    let Some(row) = row.filter(|row| row.seller_id == seller_id) else {
        let message = "Ad creative not found in this shop.";
        return Ok(Err(Refusal::new(404, "not_found", message)));
    };
    let refused = |code, message| Ok(Err(Refusal::new(409, code, message)));
    if row.status == "removed" {
        return refused(
            "creative_removed",
            "eno removed this ad creative; it can no longer run.",
        );
    }
    if row.status != "approved" {
        return refused(
            "creative_refused",
            "This ad creative did not pass the review; change it and submit it again.",
        );
    }
    // The landing page is read at the review only, so what is bought again and again must be looked at again.
    let age = DbTime::now().millis() - row.reviewed_at.millis();
    if !counts_here(cx, &row.review_model) || age > APPROVAL_VALID_MS {
        return refused(
            "creative_review_stale",
            "This ad creative's review is too old or does not count here; submit it again for a new review.",
        );
    }
    Ok(Ok(AdCreativeRef {
        id: row.id,
        content_hash: row.content_hash,
    }))
}

/// Which rows an activation may start. It is part of the UPDATE, so of two that race one wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// `pending` or `unknown`
    OpenX402,
    /// An order by bank transfer that awaits its money, or was cancelled for one of these reasons.
    Bank {
        payable_cancelled: &'static [&'static str],
    },
}

/// What the row keeps of the payment. `None` leaves the column as it is.
#[derive(Clone, Default)]
pub struct Paid {
    pub tx_hash: Option<String>,
    pub settlement: Option<Value>,
    pub payload: Option<Value>,
}

/// As [`AdRow`]'s: the payload can hold a signature.
impl fmt::Debug for Paid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Paid")
            .field("tx_hash", &self.tx_hash)
            .finish_non_exhaustive()
    }
}

/// Paid, so it runs: the only way a row becomes `active`, for both ways to pay. Under the lock of its target, so that two runs of one
/// target follow each other. A creative that eno removed meanwhile never starts: its row goes to `review`, for a refund by hand.
///
/// `paid` gets the row's `payloadJson`. `at`: when it starts at the earliest, by default the moment the lock was had. The answer's flag
/// says whether this call did it; when not, the row is as another left it.
///
/// # Errors
/// Those of the database, and when there is no such row.
pub async fn activate_row(
    cx: &Cx,
    id: &str,
    from: From,
    paid: impl FnOnce(&Value) -> Paid + Send + 'static,
    at: Option<DbTime>,
) -> Result<(AdRow, bool), AdError> {
    #[derive(sqlx::FromRow)]
    #[sqlx(rename_all = "camelCase")]
    struct Row {
        duration_sec: i32,
        listing_id: Option<String>,
        creative_id: Option<String>,
        seller_id: String,
        payload_json: Value,
    }

    let (own, id) = (cx.clone(), id.to_owned());
    let work = cx.db.transaction(move |tx| {
        Box::pin(async move {
            // Neither the target nor the payload of an open row ever changes, so both can be read before the lock.
            let row: Row = sqlx::query_as(
                r#"SELECT "durationSec", "listingId", "creativeId", "sellerId", "payloadJson" FROM "ListingAd" WHERE id = $1"#,
            )
            .bind(&id)
            .fetch_one(&mut **tx)
            .await?;
            let target = AdTarget::of(row.listing_id, row.creative_id.clone())
                .ok_or_else(|| AdError::Other("ads: a row with no target".to_owned()))?;
            tx.lock(&ad_lock_key(&target)).await?;

            let mut runs = true;
            if let Some(creative) = row.creative_id.filter(|id| !id.is_empty()) {
                let found: Option<(String, String, String)> = sqlx::query_as(
                    r#"SELECT status, "sellerId", "reviewModel" FROM "AdCreative" WHERE id = $1"#,
                )
                .bind(&creative)
                .fetch_optional(&mut **tx)
                .await?;
                runs = found.is_some_and(|(status, seller, model)| {
                    status == "approved" && seller == row.seller_id && counts_here(&own, &model)
                });
                if !runs {
                    // Money moved for an ad that will not run.
                    log_error(
                        info("ads: paid for a creative that can no longer run"),
                        context([
                            ("op", "ads.creative-removed-paid"),
                            ("adId", &id),
                            ("creativeId", &creative),
                        ]),
                    );
                }
            }
            let span = if runs {
                let now = at.unwrap_or_else(DbTime::now);
                let (listing_id, creative_id) = target.columns();
                let last: Option<DbTime> = sqlx::query_scalar(
                    r#"SELECT "endsAt" FROM "ListingAd"
                       WHERE ("listingId" = $1 OR "creativeId" = $2) AND status = 'active' AND "endsAt" > $3
                       ORDER BY "endsAt" DESC LIMIT 1"#,
                )
                .bind(listing_id)
                .bind(creative_id)
                .bind(now)
                .fetch_optional(&mut **tx)
                .await?;
                let starts = last.unwrap_or(now);
                let ends = starts.millis() + i64::from(row.duration_sec) * 1000;
                let ends = DbTime::from_millis(ends)
                    .ok_or_else(|| AdError::Other("ads: a run without an end".to_owned()))?;
                Some((starts, ends))
            } else {
                None
            };
            let paid = paid(&row.payload_json);
            let (bank, cancelled) = match from {
                From::OpenX402 => (false, &[][..]),
                From::Bank { payable_cancelled } => (true, payable_cancelled),
            };
            let done = sqlx::query(
                r#"UPDATE "ListingAd"
                   SET status = $2, "startsAt" = coalesce($3, "startsAt"), "endsAt" = coalesce($4, "endsAt"),
                       "txHash" = coalesce($5, "txHash"), "settlementJson" = coalesce($6, "settlementJson"),
                       "payloadJson" = coalesce($7, "payloadJson"), "failReason" = $8, "updatedAt" = $9
                   WHERE id = $1 AND CASE WHEN $10
                     THEN via = $11 AND (status = $12 OR (status = $13 AND "failReason" = ANY($14)))
                     ELSE status = ANY($15) END"#,
            )
            .bind(&id)
            .bind(if runs { ACTIVE } else { REVIEW })
            .bind(span.map(|span| span.0))
            .bind(span.map(|span| span.1))
            .bind(paid.tx_hash)
            .bind(paid.settlement)
            .bind(paid.payload)
            .bind((!runs).then_some(CREATIVE_REMOVED_PAID))
            .bind(DbTime::now())
            .bind(bank)
            .bind(BANK_VIA)
            .bind(BANK_AWAITING)
            .bind(BANK_CANCELLED)
            .bind(cancelled)
            .bind(OPEN)
            .execute(&mut **tx)
            .await?;
            let ad = sqlx::query_as(AD_BY_ID)
                .bind(&id)
                .fetch_one(&mut **tx)
                .await?;
            Ok((ad, done.rows_affected() > 0))
        })
    });
    work.await
}

/// An open row whose payment settled.
async fn activate(cx: &Cx, id: &str, settled: &SettlementResponse) -> Result<AdRow, AdError> {
    let settlement = serde_json::to_value(settled).map_err(|e| AdError::Other(e.to_string()))?;
    let paid = Paid {
        tx_hash: Some(settled.transaction.clone()),
        settlement: Some(settlement),
        payload: None,
    };
    let started = activate_row(cx, id, From::OpenX402, move |_| paid, None).await?;
    Ok(started.0)
}

async fn ad_by_id(db: &Db, id: &str) -> Result<AdRow, DbError> {
    let ad = sqlx::query_as(AD_BY_ID).bind(id).fetch_one(db).await?;
    Ok(ad)
}

async fn ad_by_payment(db: &Db, payment_id: &str) -> Result<Option<AdRow>, DbError> {
    let ad = sqlx::query_as(select_ad!(r#"WHERE "paymentId" = $1"#))
        .bind(payment_id)
        .fetch_optional(db)
        .await?;
    Ok(ad)
}

/// Writes what is known of a row that still has one of the statuses `from`. `None` leaves the column as it is.
async fn note(
    db: &Db,
    id: &str,
    from: &[&str],
    status: Option<&str>,
    reason: &str,
    settlement: Option<&SettlementResponse>,
) -> Result<(), AdError> {
    let settlement = settlement.map(serde_json::to_value).transpose();
    sqlx::query(
        r#"UPDATE "ListingAd"
           SET status = coalesce($3, status), "failReason" = $4, "settlementJson" = coalesce($5, "settlementJson"), "updatedAt" = $6
           WHERE id = $1 AND status = ANY($2)"#,
    )
    .bind(id)
    .bind(from)
    .bind(status)
    .bind(reason)
    .bind(settlement.map_err(|e| AdError::Other(e.to_string()))?)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(())
}

/// The offer the row was bought at. Never today's: the price, the wallet or the network may have changed.
fn row_requirements(ad: &AdRow) -> PaymentRequirements {
    let extra = ad.payload_json.pointer("/accepted/extra");
    let word = |name: &str| match extra.and_then(|extra| extra.get(name)) {
        None | Some(Value::Null) => String::new(),
        said => value::to_text(said),
    };
    PaymentRequirements {
        scheme: "exact".to_owned(),
        network: ad.network.clone(),
        amount: ad.amount.clone(),
        asset: ad.asset.clone(),
        pay_to: ad.pay_to.clone(),
        max_timeout_seconds: 300,
        extra: Extra {
            name: word("name"),
            version: word("version"),
        },
    }
}

/// What became of an open row.
enum After {
    Untouched,
    Started(Box<AdRow>),
    /// Written, by us or by somebody else: read it again.
    Changed,
}

/// Finds out what became of a payment without an outcome, from the chain. A `pending` row that nobody touched for a minute is sent to the
/// facilitator once more, if `resettle`: its request died before the answer.
///
/// # Errors
/// Only when the row cannot be read again at the end; what was written is saved then. TypeScript lets the same error out. Any other
/// error is logged, and the answer is the row as it was given.
async fn reconcile_ad(
    cx: &Cx,
    cfg: &X402Config,
    ad: AdRow,
    now: DbTime,
    resettle: bool,
) -> Result<AdRow, DbError> {
    if !OPEN.contains(&ad.status.as_str()) {
        return Ok(ad);
    }
    match look_up(cx, cfg, &ad, now, resettle).await {
        Ok(After::Untouched) => Ok(ad),
        Ok(After::Started(started)) => Ok(*started),
        Ok(After::Changed) => ad_by_id(&cx.db, &ad.id).await,
        Err(error) => {
            log_error(
                info(error),
                context([("op", "ads.reconcile"), ("adId", &ad.id)]),
            );
            // This moves `updatedAt` too, so the sweep goes on to the others.
            let touched = note(&cx.db, &ad.id, OPEN, None, "reconcile_error", None).await;
            if let Err(error) = touched {
                log_error(info(error), context([("op", "ads.reconcile-touch")]));
            }
            Ok(ad)
        }
    }
}

async fn look_up(
    cx: &Cx,
    cfg: &X402Config,
    ad: &AdRow,
    now: DbTime,
    resettle: bool,
) -> Result<After, AdError> {
    let (db, id) = (&cx.db, ad.id.as_str());
    let ours = row_requirements(ad);
    let rpc = cx.config.get("X402_RPC_URL");
    let valid_before = number::from_text(&ad.auth_valid_before);
    let paid = ChainTarget {
        network: ad.network.clone(),
        asset: ad.asset.clone(),
        pay_to: ad.pay_to.clone(),
    };
    let lookup = Lookup {
        from: ad.auth_from.clone(),
        nonce: ad.auth_nonce.clone(),
        amount: ad.amount.clone(),
        since: ad.created_at,
        valid_before,
    };
    let cancelled = match find_authorization_payment(&cx.fetch, rpc, &paid, &lookup).await? {
        ChainPayment::Found { tx_hash } => {
            let settled = SettlementResponse {
                success: true,
                transaction: tx_hash,
                network: ad.network.clone(),
                payer: Some(ad.auth_from.clone()),
                error_reason: None,
                amount: None,
            };
            return Ok(After::Started(Box::new(activate(cx, id, &settled).await?)));
        }
        ChainPayment::NotFound { cancelled } => cancelled,
    };

    if now.millis() as f64 / 1000.0 > valid_before + EXPIRY_GRACE_S {
        let (from, nonce) = (ad.auth_from.as_str(), ad.auth_nonce.as_str());
        let used = authorization_used(&cx.fetch, rpc, &ad.network, &ad.asset, from, nonce).await?;
        let (status, reason) = if !used {
            (FAILED, UNPAID_EXPIRED)
        } else if cancelled {
            (FAILED, UNPAID_CANCELLED)
        } else {
            // Never "failed": the money may have moved. After a week of sweeps a person looks.
            log_warn(
                "ads.reconcile used but no transfer found",
                context([("adId", id)]),
            );
            let review = now.millis() - ad.created_at.millis() > REVIEW_AFTER_MS;
            if review {
                log_error(
                    info("ads: payment needs review"),
                    context([
                        ("op", "ads.review"),
                        ("adId", id),
                        ("from", from),
                        ("nonce", nonce),
                    ]),
                );
            }
            let status = if review { REVIEW } else { UNKNOWN };
            (status, "used_no_transfer_found")
        };
        note(db, id, OPEN, Some(status), reason, None).await?;
        return Ok(After::Changed);
    }

    let stale = now.millis() - ad.updated_at.millis() >= STALE_PENDING_MS;
    if !resettle || ad.status != PENDING || !stale {
        return Ok(After::Untouched);
    }
    let Some(payload) = parse_payload(&ad.payload_json) else {
        return Ok(After::Untouched);
    };
    // ⛔ Claimed just before the money is asked for: `ad` may be an old reading. Only who moves exactly the row it read sends it.
    let claimed = sqlx::query(
        r#"UPDATE "ListingAd" SET "updatedAt" = $3 WHERE id = $1 AND status = 'pending' AND "updatedAt" = $2"#,
    )
    .bind(id)
    .bind(ad.updated_at)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    if claimed.rows_affected() == 0 {
        return Ok(After::Changed);
    }
    // To today's facilitator, whose key we have, with the row's own offer.
    let detail = match facilitator_settle(&cx.fetch, cfg, &payload, &ours).await {
        SettleOutcome::Settled { response } => {
            return Ok(After::Started(Box::new(activate(cx, id, &response).await?)));
        }
        SettleOutcome::Refused { reason, .. } => reason,
        SettleOutcome::Unknown { detail } => detail,
    };
    // Not a failure: the first question may still be on its way to the chain.
    let reason = text::utf16_truncate(&detail, 200);
    note(db, id, OPEN, Some(UNKNOWN), &reason, None).await?;
    Ok(After::Changed)
}

#[derive(Clone, Debug)]
pub struct ReconcileOptions {
    /// `None` or "": every shop.
    pub seller_id: Option<String>,
    pub limit: i64,
    /// `false` only looks up and never asks for a settlement.
    pub resettle: bool,
}

impl Default for ReconcileOptions {
    fn default() -> Self {
        Self {
            seller_id: None,
            limit: 50,
            resettle: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Swept {
    pub checked: usize,
    pub activated: usize,
    pub failed: usize,
}

/// Looks up the open rows nobody came back for, the one tried longest ago first. It goes on when the caller leaves, and ends early when the
/// service stops.
///
/// # Errors
/// Those of [`reconcile_ad`]: the rows after it are not looked at.
pub async fn reconcile_open_ads(
    cx: &Cx,
    cfg: &X402Config,
    o: ReconcileOptions,
) -> Result<Swept, DbError> {
    let (cx, cfg) = (cx.clone(), cfg.clone());
    let db = cx.db.clone();
    let sweep = async move {
        let before = DbTime::from_millis(DbTime::now().millis() - STALE_PENDING_MS);
        let rows: Vec<AdRow> = sqlx::query_as(select_ad!(
            r#"WHERE status = ANY($1) AND "updatedAt" < $2 AND ($3::text IS NULL OR "sellerId" = $3)
               ORDER BY "updatedAt", id LIMIT $4"#
        ))
        .bind(OPEN)
        .bind(before)
        .bind(o.seller_id.filter(|id| !id.is_empty()))
        .bind(o.limit)
        .fetch_all(&cx.db)
        .await?;
        let mut swept = Swept::default();
        for row in rows {
            if cx.db.is_stopping() {
                break;
            }
            let after = reconcile_ad(&cx, &cfg, row, DbTime::now(), o.resettle).await?;
            swept.checked += 1;
            swept.activated += usize::from(after.status == ACTIVE);
            swept.failed += usize::from(after.status == FAILED);
        }
        Ok(swept)
    };
    db.run_to_end(sweep).await
}

fn under_review(ad: &AdRow) -> BookResult {
    BookResult::Refused(Refusal {
        status: 409,
        code: "payment_under_review",
        message: Cow::Owned(format!(
            "This payment is being checked by hand. Write to support@eno.vn with the ad id {}.",
            ad.id
        )),
    })
}

fn stored(ad: &AdRow) -> Option<Settlement> {
    let stored = ad.settlement_json.clone();
    stored.filter(|s| !s.is_null()).map(Settlement::Stored)
}

fn stored_or_made(ad: &AdRow) -> Settlement {
    stored(ad).unwrap_or_else(|| {
        Settlement::Stored(json!({
            "success": true, "transaction": ad.tx_hash.as_deref().unwrap_or(""), "network": ad.network, "payer": ad.auth_from,
        }))
    })
}

/// Whether the payment's row advertises what the request names. A creative that was reviewed again is a new row with the same content
/// from the same shop, and still the same ad.
async fn same_target(db: &Db, ad: &AdRow, target: &AdTarget) -> Result<bool, DbError> {
    let wanted = match target {
        AdTarget::Listing(id) => return Ok(ad.listing_id.as_ref() == Some(id)),
        AdTarget::Creative(id) => id,
    };
    let Some(own) = ad.creative_id.as_ref().filter(|id| !id.is_empty()) else {
        return Ok(false);
    };
    if own == wanted {
        return Ok(true);
    }
    let same = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "AdCreative" a JOIN "AdCreative" b USING ("sellerId", "contentHash") WHERE a.id = $1 AND b.id = $2)"#,
    )
    .bind(own)
    .bind(wanted)
    .fetch_one(db)
    .await?;
    Ok(same)
}

/// The answer to a payment that has its row already.
async fn outcome_of(
    cx: &Cx,
    cfg: &X402Config,
    ad: AdRow,
    target: &AdTarget,
    seller_id: &str,
) -> Result<BookResult, AdError> {
    if ad.seller_id != seller_id || !same_target(&cx.db, &ad, target).await? {
        let message = "This payment was already used for another ad.";
        let refusal = Refusal::new(409, "payment_already_used", message);
        return Ok(BookResult::Refused(refusal));
    }
    let failed = |ad: &AdRow, otherwise: &str, settlement| {
        let reason = ad.fail_reason.as_deref().filter(|r| !r.is_empty());
        BookResult::PaymentFailed {
            reason: reason.unwrap_or(otherwise).to_owned(),
            settlement,
        }
    };
    if ad.status == FAILED {
        return Ok(failed(&ad, "settle_refused", stored(&ad)));
    }
    let after = reconcile_ad(cx, cfg, ad, DbTime::now(), true).await?;
    Ok(match after.status.as_str() {
        ACTIVE => booked(after, true),
        FAILED => failed(&after, "unpaid", None),
        REVIEW => under_review(&after),
        _ => BookResult::Pending { ad: after },
    })
}

fn booked(ad: AdRow, replay: bool) -> BookResult {
    BookResult::Booked {
        settlement: stored_or_made(&ad),
        ad,
        replay,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Http,
    Mcp,
}

impl Via {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Mcp => "mcp",
        }
    }
}

#[derive(Clone)]
pub struct BookRequest {
    pub cfg: X402Config,
    pub key_id: String,
    pub seller_id: String,
    /// The person behind the credential: while creative ads are in their private test only an admin books one.
    pub profile_id: Option<String>,
    /// This or `creative_id`, not both. "" is as good as none.
    pub listing_id: Option<String>,
    pub creative_id: Option<String>,
    pub raw_payload: Value,
    pub via: Via,
    /// As [`crate::x402_config::ad_hours`] reads them; a week by default. The price and the length of the run.
    pub hours: Option<u32>,
}

/// As [`AdRow`]'s.
impl fmt::Debug for BookRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BookRequest").finish_non_exhaustive()
    }
}

/// A field nobody knows may hold U+0000, which JSON allows and a column of Postgres does not.
fn holds_nul(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains('\0'),
        Value::Array(items) => items.iter().any(holds_nul),
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| key.contains('\0') || holds_nul(value)),
        _ => false,
    }
}

/// Books an ad for a signed payment. It goes on to its end when the buyer hangs up, because the money may have moved.
///
/// # Errors
/// Those of the database and of the feed's filter. After the settlement the row still holds the whole authorization, and the same payment
/// sent again, or the sweep, finds it.
pub async fn book_ad(cx: &Cx, p: BookRequest) -> Result<BookResult, AdError> {
    let cx = cx.clone();
    let db = cx.db.clone();
    db.run_to_end(async move { book(&cx, p).await }).await
}

async fn book(cx: &Cx, p: BookRequest) -> Result<BookResult, AdError> {
    let refused = |refusal| Ok(BookResult::Refused(refusal));
    let hours = p.hours.unwrap_or(AD_WEEK_HOURS);
    let named = |id: &Option<String>| id.as_ref().is_some_and(|id| !id.is_empty());
    let target = if named(&p.listing_id) && named(&p.creative_id) {
        None
    } else {
        AdTarget::of(p.listing_id, p.creative_id)
    };
    let Some(target) = target else {
        let message = "Name either a listingId or a creative, not both.";
        return refused(Refusal::new(400, "invalid_input", message));
    };
    let is_creative = matches!(target, AdTarget::Creative(_));
    if is_creative && hours > AD_CREATIVE_MAX_HOURS {
        return refused(Refusal {
            status: 400,
            code: "invalid_input",
            message: Cow::Owned(format!(
                "A creative ad runs 1 to {AD_CREATIVE_MAX_HOURS} hours."
            )),
        });
    }

    // ⛔ The same payment finds its row before it is held against today's offer: a new price must not strand a paid ad.
    let Some(shape) = parse_payload(&p.raw_payload) else {
        return Ok(BookResult::PaymentInvalid {
            reason: "invalid_payload".to_owned(),
        });
    };
    let payment_id = payment_id_of(
        &shape.accepted.network,
        &shape.accepted.asset,
        &shape.authorization.from,
        &shape.authorization.nonce,
    );
    if let Some(existing) = ad_by_payment(&cx.db, &payment_id).await? {
        return outcome_of(cx, &p.cfg, existing, &target, &p.seller_id).await;
    }

    let ours = ad_requirements(&p.cfg, hours);
    let now = DbTime::now().millis().div_euclid(1000);
    let payload = match check_payload(&p.raw_payload, &ours, now) {
        Ok(payload) => payload,
        Err(reason) => {
            return Ok(BookResult::PaymentInvalid {
                reason: reason.to_string(),
            });
        }
    };

    // The target, before anybody is asked about money.
    if is_creative && !creative_ads_allowed(cx, p.profile_id.as_deref()).await? {
        return refused(CREATIVE_ADS_NOT_OPEN);
    }
    let refusal = match &target {
        AdTarget::Creative(id) => check_ad_creative(cx, id, &p.seller_id).await?.err(),
        AdTarget::Listing(id) => check_ad_listing(cx, id, &p.seller_id).await?.err(),
    };
    if let Some(refusal) = refusal {
        return refused(refusal);
    }

    // The row could not hold it: the buyer hears that before anybody is asked about money.
    if holds_nul(payload.as_json()) {
        return Ok(BookResult::PaymentInvalid {
            reason: "invalid_payload".to_owned(),
        });
    }

    match facilitator_verify(&cx.fetch, &p.cfg, &payload, &ours).await {
        VerifyOutcome::Valid { .. } => {}
        VerifyOutcome::Invalid { reason } => return Ok(BookResult::PaymentInvalid { reason }),
        VerifyOutcome::Error { detail } => {
            log_warn("ads.verify unavailable", context([("detail", &detail)]));
            return Ok(BookResult::Unavailable {
                message: "The payment service did not answer; nothing was charged. Try again in a minute.",
            });
        }
    }

    let duration = i32::try_from(hours.saturating_mul(3600))
        .map_err(|_| AdError::Other("ads: too many hours".to_owned()))?;
    let (listing_id, creative_id) = target.columns();
    let now = DbTime::now();
    let written: Result<AdRow, sqlx::Error> = sqlx::query_as(concat!(
        r#"INSERT INTO "ListingAd" (id, "listingId", "creativeId", "sellerId", "bookedByKeyId", via, status, "durationSec", amount, asset,
             network, "payTo", "paymentId", "authFrom", "authNonce", "authValidBefore", signature, "payloadJson", impressions, clicks,
             "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, 'pending', $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, 0, 0, $18, $18) RETURNING "#,
        ad_columns!()
    ))
    .bind(cuid())
    .bind(listing_id)
    .bind(creative_id)
    .bind(&p.seller_id)
    .bind(&p.key_id)
    .bind(p.via.as_str())
    .bind(duration)
    .bind(&ours.amount)
    .bind(&ours.asset)
    .bind(&ours.network)
    .bind(&ours.pay_to)
    .bind(&payment_id)
    .bind(text::to_lower_case(&payload.authorization.from))
    .bind(text::to_lower_case(&payload.authorization.nonce))
    .bind(&payload.authorization.valid_before)
    .bind(&payload.signature)
    .bind(payload.as_json())
    .bind(now)
    .fetch_one(cx.db.one_write())
    .await;
    let row = match written.map_err(DbError::from) {
        Ok(row) => row,
        Err(error) => {
            // The same payment came twice at once, and the other request was first.
            if error.kind() == DbErrorKind::UniqueViolation
                && let Some(raced) = ad_by_payment(&cx.db, &payment_id).await?
            {
                return outcome_of(cx, &p.cfg, raced, &target, &p.seller_id).await;
            }
            return Err(error.into());
        }
    };

    let (detail, response) = match facilitator_settle(&cx.fetch, &p.cfg, &payload, &ours).await {
        SettleOutcome::Settled { response } => return start(cx, &row.id, response).await,
        SettleOutcome::Refused { reason, response } if settled_before_broadcast(&reason) => {
            // ⛔ The buyer hears "refused", the row stays open: the signed payment is public once it was sent, and anybody may still
            // carry it out before it ends.
            let kept = response.as_ref();
            note(&cx.db, &row.id, &[PENDING], Some(UNKNOWN), &reason, kept).await?;
            return Ok(BookResult::PaymentFailed {
                reason,
                settlement: response.map(Settlement::Fresh),
            });
        }
        SettleOutcome::Refused { reason, response } => (reason, response),
        SettleOutcome::Unknown { detail } => (detail, None),
    };
    // Lost, or refused in a way that does not prove that nothing was sent: the chain decides.
    log_warn(
        "ads.settle outcome not final",
        context([("adId", &row.id), ("detail", &detail)]),
    );
    let reason = text::utf16_truncate(&detail, 200);
    let kept = response.as_ref();
    note(&cx.db, &row.id, &[PENDING], Some(UNKNOWN), &reason, kept).await?;
    let fresh = ad_by_id(&cx.db, &row.id).await?;
    let after = reconcile_ad(cx, &p.cfg, fresh, DbTime::now(), true).await?;
    Ok(match after.status.as_str() {
        ACTIVE => booked(after, false),
        REVIEW => under_review(&after),
        _ => BookResult::Pending { ad: after },
    })
}

/// The money moved: the activation is tried three times. If the database still refuses, the row stays `pending`.
async fn start(cx: &Cx, id: &str, settled: SettlementResponse) -> Result<BookResult, AdError> {
    let mut attempt = 1;
    loop {
        match activate(cx, id, &settled).await {
            Ok(ad) if ad.status == REVIEW => return Ok(under_review(&ad)),
            Ok(ad) => {
                return Ok(BookResult::Booked {
                    ad,
                    settlement: Settlement::Fresh(settled),
                    replay: false,
                });
            }
            Err(error) if attempt == ACTIVATE_TRIES => {
                let tx = &settled.transaction;
                log_error(
                    info(&error),
                    context([("op", "ads.activate"), ("adId", id), ("tx", tx)]),
                );
                return Err(error);
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(250) * attempt).await,
        }
        attempt += 1;
    }
}

/// What an ad has done, in the names and the order the API shows. Impressions and clicks are exact; the listing's views and contacts are
/// those of the ad's days, from the daily snapshots.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AdStats {
    pub id: String,
    pub listing_id: Option<String>,
    pub creative_id: Option<String>,
    pub status: String,
    pub hours: i32,
    pub starts_at: Option<DbTime>,
    pub ends_at: Option<DbTime>,
    pub impressions: i32,
    pub clicks: i32,
    pub listing_views: Option<i64>,
    pub listing_contacts: Option<i64>,
    /// ⛔ The row's own: 99000 dong are not 0.099 USDC.
    pub currency: &'static str,
    pub amount_usdc_atomic: Option<String>,
    /// Whole dong. A double, as in JavaScript: write it with [`js_compat::json::stringify`].
    pub amount_vnd: Option<f64>,
    pub network: String,
    pub tx_hash: Option<String>,
}

/// A listing's views and contacts up to a day.
type Reach = (i32, i32);

/// The listing's views and contacts during the ad. `None` for a creative, for an ad shorter than a day, which the snapshots cannot show,
/// and when a snapshot is missing.
async fn listing_reach(db: &Db, ad: &AdRow, now: DbTime) -> Result<Option<(i64, i64)>, DbError> {
    let listing = ad.listing_id.as_ref().filter(|id| !id.is_empty());
    let started = ad.starts_at.filter(|starts| *starts <= now);
    let (Some(listing), Some(starts)) = (listing, started) else {
        return Ok(None);
    };
    if ad.status != ACTIVE || ad.duration_sec < 86_400 {
        return Ok(None);
    }
    let base: Option<Reach> = sqlx::query_as(
        r#"SELECT views, leads FROM "ListingDailyStat" WHERE "listingId" = $1 AND day < $2 ORDER BY day DESC LIMIT 1"#,
    )
    .bind(listing)
    .bind(starts.as_utc().date())
    .fetch_optional(db)
    .await?;
    let Some(base) = base else {
        return Ok(None);
    };
    let end: Option<Reach> = match ad.ends_at.filter(|ends| *ends <= now) {
        Some(ends) => {
            sqlx::query_as(
                r#"SELECT views, leads FROM "ListingDailyStat" WHERE "listingId" = $1 AND day <= $2 ORDER BY day DESC LIMIT 1"#,
            )
            .bind(listing)
            .bind(ends.as_utc().date())
            .fetch_optional(db)
            .await?
        }
        None => {
            sqlx::query_as(r#"SELECT views, "contactCount" FROM "Listing" WHERE id = $1"#)
                .bind(listing)
                .fetch_optional(db)
                .await?
        }
    };
    let grown = |end: i32, base: i32| (i64::from(end) - i64::from(base)).max(0);
    Ok(end.map(|end| (grown(end.0, base.0), grown(end.1, base.1))))
}

/// The shop's paid ads, the newest first, at most 100. With `cfg` its own open rows are looked up first, five at most, and nothing is sent
/// to the facilitator; the tool `list_ads`, which promises only to read, passes none.
///
/// # Errors
/// Those of the database.
pub async fn shop_ads(
    cx: &Cx,
    seller_id: &str,
    limit: i64,
    cfg: Option<&X402Config>,
) -> Result<Vec<AdStats>, DbError> {
    if let Some(cfg) = cfg {
        let own = ReconcileOptions {
            seller_id: Some(seller_id.to_owned()),
            limit: 5,
            resettle: false,
        };
        if let Err(error) = reconcile_open_ads(cx, cfg, own).await {
            log_error(info(error), context([("op", "ads.reconcile-shop")]));
        }
    }
    // A bank order that awaits its transfer, or was cancelled, is no ad.
    let ads: Vec<AdRow> = sqlx::query_as(select_ad!(
        r#"WHERE "sellerId" = $1 AND status = ANY($2) ORDER BY "createdAt" DESC, id DESC LIMIT $3"#
    ))
    .bind(seller_id)
    .bind(&[ACTIVE, PENDING, UNKNOWN, REVIEW][..])
    .bind(limit.clamp(1, 100))
    .fetch_all(&cx.db)
    .await?;
    let now = DbTime::now();
    let mut out = Vec::with_capacity(ads.len());
    for ad in ads {
        let reach = listing_reach(&cx.db, &ad, now).await?;
        let (currency, usdc, vnd) = match ad_currency(&ad.asset) {
            AdCurrency::Usdc => ("USDC", Some(ad.amount), None),
            AdCurrency::Vnd => ("VND", None, Some(number::from_text(&ad.amount))),
        };
        out.push(AdStats {
            id: ad.id,
            listing_id: ad.listing_id,
            creative_id: ad.creative_id,
            status: ad.status,
            // To the nearest hour, a half up.
            hours: ad.duration_sec.saturating_add(1800).div_euclid(3600),
            starts_at: ad.starts_at,
            ends_at: ad.ends_at,
            impressions: ad.impressions,
            clicks: ad.clicks,
            listing_views: reach.map(|reach| reach.0),
            listing_contacts: reach.map(|reach| reach.1),
            currency,
            amount_usdc_atomic: usdc,
            amount_vnd: vnd,
            network: ad.network,
            tx_hash: ad.tx_hash,
        });
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "book_tests.rs"]
mod tests;
