//! `src/lib/ads/bank.ts`; unit `shared:lib/ads#1`, note `shared-lib_ads-1.md`.
//!
//! An ad bought by bank transfer. The shop chooses a listing of its own, or its own reviewed creative, and a period, and gets a code with
//! the amount and a reference. An admin who sees the money presses Mark paid, and the ad starts as one paid over x402 does
//! ([`activate_row`]).
//!
//! ⛔ An order is a row of `"ListingAd"`, but no ad: every reader of paid ads names the statuses it reads, and [`BANK_AWAITING`] and
//! [`BANK_CANCELLED`] are never among them. ⛔ The row holds the name of our bank, never the account.
//!
//! ⛔ An unpaid order lapses by its age alone; the shop's next order writes it down. A lapsed order and one that the shop cancelled can still
//! be marked paid, because a transfer may land on them. Only eno's own Cancel closes one for good.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    fmt,
    future::Future,
    time::Duration,
};

use eno_base::{
    admin_macros::{Locale2, pick_locale},
    edition::Edition,
    log::ErrorInfo,
    vnd::{MoneyLocale, format_money_full},
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbErrorKind, DbTime, Window, cuid, sqlx};
use eno_listings::serialize::safe_parse;
use eno_send::mail::MailMessage;
use eno_session::admin::AdminEmails;
use eno_trust::push::{PushDelivery, PushInput, PushText};
use indexmap::IndexMap;
use js_compat::{date, number};
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    bank_config::{BankConfig, bank_config, bank_qr, new_ad_reference},
    bank_periods::{BANK_AWAITING, BANK_CANCELLED, BANK_ORDER_DAYS, BankPeriod},
    book::{
        self, AD_EXCLUDED_SUBCATEGORIES, AdError, AdRow, Paid, activate_row, check_ad_creative,
        check_ad_listing,
    },
    creative_gate::creative_ads_allowed,
};
#[cfg(not(test))]
use eno_base::log::{log_error, log_info};
#[cfg(not(test))]
use eno_send::mail::send_mail;
#[cfg(not(test))]
use eno_trust::push::send_push_to_profile;
#[cfg(test)]
use tests::stand_in::{log_error, log_info, send_mail, send_push_to_profile};

mod feed;

pub const BANK_VIA: &str = "bank";
const BANK_ORDERS_PER_HOUR: i32 = 10;
/// The money landed for a listing that no longer runs: a refund by hand.
const LISTING_GONE_PAID: &str = "listing_not_live_after_payment";
const DAY_MS: i64 = 86_400_000;
pub(crate) const BANK_ORDER_TTL_MS: i64 = BANK_ORDER_DAYS * DAY_MS;
/// For so long after its week an admin still sees an order that lapsed or that the shop cancelled.
const ADMIN_EXPIRED_WINDOW_MS: i64 = 30 * DAY_MS;

const ACTIVE: &str = "active";
const REVIEW: &str = "review";
const EXPIRED: &str = "expired";
const CANCELLED_BY_SHOP: &str = "cancelled_by_shop";
const CANCELLED_BY_ENO: &str = "cancelled_by_eno";
/// A cancelled order with one of these reasons can still be marked paid.
const PAYABLE_CANCELLED: &[&str] = &[EXPIRED, CANCELLED_BY_SHOP];

/// Where an admin matches the transfer and presses Mark paid.
const ADMIN_ADS_URL: &str = "/admin/catalogue?tab=ads";
const SHOP_ADS_URL: &str = "/dashboard/ads";
/// For the bells and pushes of one notice, and for one mail. A push alone may take half a minute.
const NOTICE_LIMIT: Duration = Duration::from_secs(120);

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
/// An UPDATE of one order that can still be paid: [`payable`] in SQL. `$1` is the id, `$2` [`PAYABLE_CANCELLED`], `$5` the time of the change.
macro_rules! update_payable {
    ($set:literal) => {
        concat!(
            r#"UPDATE "ListingAd" SET "updatedAt" = $5, "#,
            $set,
            r#" WHERE id = $1 AND via = 'bank' AND (status = 'awaiting_transfer' OR (status = 'cancelled' AND "failReason" = ANY($2)))"#
        )
    };
}

// ── What the shop and the admin read ──

/// The order's own facts, which every writer keeps when it adds its own.
fn payload_of(payload: &Value) -> Map<String, Value> {
    payload.as_object().cloned().unwrap_or_default()
}

fn period_of(ad: &AdRow) -> BankPeriod {
    let period = ad.payload_json.get("period").and_then(Value::as_str);
    period
        .and_then(BankPeriod::parse)
        .unwrap_or(BankPeriod::Week)
}

/// A date past the calendar stays what it was.
pub(crate) fn later(time: DbTime, ms: i64) -> DbTime {
    DbTime::from_millis(time.millis().saturating_add(ms)).unwrap_or(time)
}

fn expires_at(ad: &AdRow) -> DbTime {
    later(ad.created_at, BANK_ORDER_TTL_MS)
}

/// When the shop said that it paid. Its word only.
fn payer_paid_at(ad: &AdRow) -> Option<DbTime> {
    said_paid(ad.payload_json.get("payerPaidAt")?.as_str()?)
}

/// `None` for words that are no time.
pub(crate) fn said_paid(said: &str) -> Option<DbTime> {
    let ms = date::parse(said).ok().filter(|ms| !ms.is_nan())?;
    DbTime::from_millis(ms as i64)
}

fn is_bank(ad: &AdRow) -> bool {
    ad.via == BANK_VIA
}

/// Whether an admin may still start it when its money lands.
#[must_use]
pub fn payable(ad: &AdRow) -> bool {
    let reason = ad.fail_reason.as_deref().unwrap_or_default();
    ad.status == BANK_AWAITING
        || (ad.status == BANK_CANCELLED && PAYABLE_CANCELLED.contains(&reason))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BankOrderStatus {
    AwaitingTransfer,
    Expired,
    Cancelled,
    Active,
    Review,
}

#[must_use]
pub fn order_status(ad: &AdRow, now: DbTime) -> BankOrderStatus {
    match ad.status.as_str() {
        BANK_AWAITING if expires_at(ad) <= now => BankOrderStatus::Expired,
        BANK_AWAITING => BankOrderStatus::AwaitingTransfer,
        BANK_CANCELLED if ad.fail_reason.as_deref() == Some(EXPIRED) => BankOrderStatus::Expired,
        BANK_CANCELLED => BankOrderStatus::Cancelled,
        REVIEW => BankOrderStatus::Review,
        _ => BankOrderStatus::Active,
    }
}

/// What is advertised.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OrderKind {
    Listing,
    Creative,
}

impl OrderKind {
    fn of(ad: &AdRow) -> Self {
        match ad.creative_id.as_deref() {
            None | Some("") => Self::Listing,
            Some(_) => Self::Creative,
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Listing => "listing",
            Self::Creative => "creative",
        }
    }
}

/// What every answer says of an order.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OrderFacts {
    pub id: String,
    pub reference: String,
    pub status: BankOrderStatus,
    pub kind: OrderKind,
    pub period: BankPeriod,
    #[serde(serialize_with = "as_javascript")]
    pub amount_vnd: f64,
    pub created_at: DbTime,
    pub expires_at: DbTime,
}

/// How to pay.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct BankPay {
    pub bank: &'static str,
    pub account_name: String,
    pub account_number: String,
    pub qr_svg: String,
}

/// The account number is for the payer, not for a log.
impl fmt::Debug for BankPay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BankPay")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BankOrderView {
    #[serde(flatten)]
    pub order: OrderFacts,
    /// Only while the order awaits its transfer and the account is set.
    pub pay: Option<BankPay>,
    pub payer_paid_at: Option<DbTime>,
}

/// 99000, never 99000.0.
fn as_javascript<S: Serializer>(n: &f64, s: S) -> Result<S::Ok, S::Error> {
    match whole(*n) {
        Some(n) => s.serialize_i64(n),
        None => s.serialize_f64(*n),
    }
}

/// `Number.isSafeInteger`
fn whole(n: f64) -> Option<i64> {
    let safe = n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0;
    safe.then_some(n as i64)
}

fn order_facts(ad: &AdRow, now: DbTime) -> OrderFacts {
    OrderFacts {
        id: ad.id.clone(),
        reference: ad.auth_nonce.clone(),
        status: order_status(ad, now),
        kind: OrderKind::of(ad),
        period: period_of(ad),
        amount_vnd: number::from_text(&ad.amount),
        created_at: ad.created_at,
        expires_at: expires_at(ad),
    }
}

/// `cfg`: our account today, `None` when nothing is sold.
#[must_use]
pub fn order_view(ad: &AdRow, now: DbTime, cfg: Option<&BankConfig>) -> BankOrderView {
    let order = order_facts(ad, now);
    let awaits = order.status == BankOrderStatus::AwaitingTransfer;
    let pay = cfg.filter(|_| awaits).and_then(|cfg| {
        let qr = bank_qr(cfg, whole(order.amount_vnd)?, &order.reference)?;
        Some(BankPay {
            bank: cfg.bank_name,
            account_name: cfg.account_name.clone(),
            account_number: cfg.account.clone(),
            qr_svg: qr.svg,
        })
    });
    BankOrderView {
        order,
        pay,
        payer_paid_at: payer_paid_at(ad),
    }
}

fn account(cx: &Cx) -> Option<BankConfig> {
    bank_config(&|name| cx.config.get(name).map(str::to_owned))
}

/// [`order_view`] with our account.
fn view(cx: &Cx, ad: &AdRow, now: DbTime) -> BankOrderView {
    order_view(ad, now, account(cx).as_ref())
}

/// `^[A-Za-z0-9_-]{1,64}$`
fn is_id(id: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    (1..=64).contains(&id.len()) && id.bytes().all(known)
}

const BY_ID: &str = select_ad!("WHERE id = $1");

/// `None` for whatever is not an order by bank transfer.
async fn order_by_id(db: &Db, id: &str) -> Result<Option<AdRow>, DbError> {
    if !is_id(id) {
        return Ok(None);
    }
    let ad: Option<AdRow> = sqlx::query_as(BY_ID).bind(id).fetch_optional(db).await?;
    Ok(ad.filter(is_bank))
}

async fn own_order(db: &Db, id: &str, seller_id: &str) -> Result<Option<AdRow>, DbError> {
    let ad = order_by_id(db, id).await?;
    Ok(ad.filter(|ad| ad.seller_id == seller_id))
}

/// The row after a write of ours.
async fn read_again(db: &Db, id: &str) -> Result<AdRow, DbError> {
    Ok(sqlx::query_as(BY_ID).bind(id).fetch_one(db).await?)
}

/// The shop's order, also a closed or a started one. `None` when it is not this shop's.
///
/// # Errors
/// Those of the database.
pub async fn get_bank_order(
    cx: &Cx,
    id: &str,
    seller_id: &str,
    now: DbTime,
) -> Result<Option<BankOrderView>, DbError> {
    let ad = own_order(&cx.db, id, seller_id).await?;
    Ok(ad.map(|ad| view(cx, &ad, now)))
}

/// An order in the shop's list, without the code.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ShopOrder {
    #[serde(flatten)]
    pub order: OrderFacts,
    pub payer_paid_at: Option<DbTime>,
    /// The listing's title or the creative's headline.
    pub target: Option<String>,
}

/// The shop's last 20 orders that still await their transfer, the newest first.
///
/// # Errors
/// Those of the database.
pub async fn shop_bank_orders(
    cx: &Cx,
    seller_id: &str,
    now: DbTime,
) -> Result<Vec<ShopOrder>, DbError> {
    let rows: Vec<AdRow> = sqlx::query_as(select_ad!(
        r#"WHERE "sellerId" = $1 AND via = 'bank' AND status = 'awaiting_transfer' AND "createdAt" > $2
           ORDER BY "createdAt" DESC, id LIMIT 20"#
    ))
    .bind(seller_id)
    .bind(later(now, -BANK_ORDER_TTL_MS))
    .fetch_all(&cx.db)
    .await?;
    let names = TargetNames::of(&cx.db, &rows, Some(seller_id)).await?;
    let shown = rows.iter().map(|ad| ShopOrder {
        order: order_facts(ad, now),
        payer_paid_at: payer_paid_at(ad),
        target: names.name(ad),
    });
    Ok(shown.collect())
}

/// What orders advertise, in words.
struct TargetNames {
    titles: HashMap<String, String>,
    headlines: HashMap<String, String>,
}

/// An id that is "" is none.
fn named(id: Option<&String>) -> Option<&str> {
    id.map(String::as_str).filter(|id| !id.is_empty())
}

fn distinct<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let ids: HashSet<&str> = ids.collect();
    ids.into_iter().collect()
}

impl TargetNames {
    /// `seller_id`: only what is this shop's own.
    async fn of(db: &Db, rows: &[AdRow], seller_id: Option<&str>) -> Result<Self, DbError> {
        let listings = distinct(rows.iter().filter_map(|r| named(r.listing_id.as_ref())));
        let creatives = distinct(rows.iter().filter_map(|r| named(r.creative_id.as_ref())));
        let read = async |sql: &'static str, ids: Vec<&str>| {
            if ids.is_empty() {
                return Ok(HashMap::new());
            }
            let names: Vec<(String, String)> = sqlx::query_as(sql)
                .bind(ids)
                .bind(seller_id)
                .fetch_all(db)
                .await?;
            Ok::<_, DbError>(names.into_iter().collect())
        };
        let (titles, headlines) = tokio::try_join!(
            read(
                r#"SELECT id, title FROM "Listing" WHERE id = ANY($1) AND ($2::text IS NULL OR "sellerId" = $2)"#,
                listings
            ),
            read(
                r#"SELECT id, headline FROM "AdCreative" WHERE id = ANY($1) AND ($2::text IS NULL OR "sellerId" = $2)"#,
                creatives
            ),
        )?;
        Ok(Self { titles, headlines })
    }

    /// An empty title is no name.
    fn name(&self, ad: &AdRow) -> Option<String> {
        let name = match named(ad.listing_id.as_ref()) {
            Some(id) => self.titles.get(id),
            None => self.headlines.get(named(ad.creative_id.as_ref())?),
        };
        name.filter(|name| !name.is_empty()).cloned()
    }
}

/// The public feed. Its filter is `buildFeedFilters` for `category=<slug>`, the edition's scope included. In production `Feeds` (`bank/feed.rs`).
pub trait CategoryFeed: Sync {
    /// Those of `ids` that the feed of the category shows, in any order.
    fn shown(
        &self,
        category: &str,
        ids: &[String],
    ) -> impl Future<Output = Result<Vec<String>, AdError>> + Send;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EligibleListing {
    pub id: String,
    pub title: String,
    pub photo: Option<String>,
}

/// The shop's listings that an ad may run on, for the form: live in the public feed of their category, in no aisle held for a licence. One
/// question to the feed for each category. The order is checked again by [`check_ad_listing`].
///
/// # Errors
/// Those of the database and of the feed.
pub async fn ad_eligible_listings(
    cx: &Cx,
    feed: &impl CategoryFeed,
    seller_id: &str,
) -> Result<Vec<EligibleListing>, AdError> {
    #[derive(sqlx::FromRow)]
    struct Mine {
        id: String,
        title: String,
        images: Option<String>,
        subcategory: Option<String>,
        category: String,
    }

    let mut mine: Vec<Mine> = sqlx::query_as(
        r#"SELECT l.id, l.title, l.images, l."subcategorySlug" AS subcategory, c.slug AS category
           FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId"
           WHERE l."sellerId" = $1 AND l.status = 'active' AND l.verified
           ORDER BY l."updatedAt" DESC, l.id LIMIT 200"#,
    )
    .bind(seller_id)
    .fetch_all(&cx.db)
    .await?;
    mine.retain(|l| {
        let aisle = l.subcategory.as_deref().unwrap_or_default();
        !AD_EXCLUDED_SUBCATEGORIES.contains(&aisle)
    });
    let mut by_category: IndexMap<&str, Vec<String>> = IndexMap::new();
    for l in &mine {
        let ids = by_category.entry(&l.category).or_default();
        ids.push(l.id.clone());
    }
    let mut live = HashSet::new();
    for (category, ids) in &by_category {
        live.extend(feed.shown(category, ids).await?);
    }
    let shown = mine.into_iter().filter(|l| live.contains(&l.id));
    Ok(shown
        .map(|l| EligibleListing {
            photo: cover_photo(l.images.as_deref()),
            id: l.id,
            title: l.title,
        })
        .collect())
}

/// The first picture that is a photo: an import may have put a video first.
#[must_use]
pub fn cover_photo(images: Option<&str>) -> Option<String> {
    let images = safe_parse(images)?;
    let photo =
        |url: &&str| (url.starts_with("https://") || url.starts_with("http://")) && !is_video(url);
    let mut urls = images.as_array()?.iter().filter_map(Value::as_str);
    urls.find(photo).map(str::to_owned)
}

/// `/\.(mp4|webm|mov|m4v)(\?|#|$)/i`
fn is_video(url: &str) -> bool {
    let url = url.to_ascii_lowercase();
    let mut after_dots = url
        .match_indices('.')
        .map(|(at, dot)| &url[at + dot.len()..]);
    after_dots.any(|rest| {
        ["mp4", "webm", "mov", "m4v"].iter().any(|kind| {
            let rest = rest.strip_prefix(kind);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['?', '#']))
        })
    })
}

// ── The shop makes an order, and may cancel it ──

#[derive(Clone, Debug)]
pub struct NewOrder {
    pub seller_id: Option<String>,
    pub profile_id: Uuid,
    /// `listing` or `creative`; what the visitor sent, if it was a text.
    pub kind: Option<String>,
    pub listing_id: Option<String>,
    pub creative_id: Option<String>,
    pub period: Option<String>,
    /// The UCP checkout that makes this order, so that its pay step finds it again.
    pub ucp_checkout: Option<String>,
    pub now: DbTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderRefusalCode {
    BankUnavailable,
    NoShop,
    BadRequest,
    CreativeAdsNotOpen,
    TargetRefused,
    RateLimited,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderRefusal {
    pub status: u16,
    pub code: OrderRefusalCode,
    /// Why the target cannot be advertised: only with [`OrderRefusalCode::TargetRefused`].
    pub reason: Option<&'static str>,
}

const fn refused(status: u16, code: OrderRefusalCode) -> OrderRefusal {
    OrderRefusal {
        status,
        code,
        reason: None,
    }
}

/// A new order. A target that is refused costs nothing of the shop's hourly budget.
///
/// # Errors
/// Those of the database and of the feed's filter.
pub async fn create_bank_order(
    cx: &Cx,
    o: NewOrder,
) -> Result<Result<BankOrderView, OrderRefusal>, AdError> {
    let (cx, db) = (cx.clone(), cx.db.clone());
    db.run_to_end(async move { create(&cx, o).await }).await
}

async fn create(cx: &Cx, o: NewOrder) -> Result<Result<BankOrderView, OrderRefusal>, AdError> {
    let Some(cfg) = account(cx) else {
        return Ok(Err(refused(503, OrderRefusalCode::BankUnavailable)));
    };
    let Some(seller_id) = o.seller_id.filter(|id| !id.is_empty()) else {
        return Ok(Err(refused(403, OrderRefusalCode::NoShop)));
    };
    let (kind, target) = match o.kind.as_deref() {
        Some("listing") => (OrderKind::Listing, o.listing_id),
        Some("creative") => (OrderKind::Creative, o.creative_id),
        _ => return Ok(Err(refused(400, OrderRefusalCode::BadRequest))),
    };
    let period = o.period.as_deref().and_then(BankPeriod::parse);
    let target = target.filter(|id| !id.is_empty());
    let (Some(period), Some(target)) = (period, target) else {
        return Ok(Err(refused(400, OrderRefusalCode::BadRequest)));
    };
    let profile_id = o.profile_id.to_string();

    let unfit = match kind {
        OrderKind::Creative => {
            if !creative_ads_allowed(cx, Some(&profile_id)).await? {
                return Ok(Err(refused(403, OrderRefusalCode::CreativeAdsNotOpen)));
            }
            check_ad_creative(cx, &target, &seller_id).await?.err()
        }
        OrderKind::Listing => check_ad_listing(cx, &target, &seller_id).await?.err(),
    };
    if let Some(unfit) = unfit {
        return Ok(Err(OrderRefusal {
            status: unfit.status,
            code: OrderRefusalCode::TargetRefused,
            reason: Some(unfit.code),
        }));
    }
    let counted = cx.db.rate_limit_strict(
        "ad-bank-order",
        &seller_id,
        BANK_ORDERS_PER_HOUR,
        Window::hours(1),
    );
    if !counted.await.success {
        return Ok(Err(refused(429, OrderRefusalCode::RateLimited)));
    }

    sqlx::query(
        r#"UPDATE "ListingAd" SET status = 'cancelled', "failReason" = 'expired', "updatedAt" = $3
           WHERE "sellerId" = $1 AND via = 'bank' AND status = 'awaiting_transfer' AND "createdAt" <= $2"#,
    )
    .bind(&seller_id)
    .bind(later(o.now, -BANK_ORDER_TTL_MS))
    .bind(DbTime::now())
    .execute(cx.db.one_write())
    .await?;

    let mut payload =
        json!({ "period": period, "priceVnd": period.price_vnd(), "createdBy": profile_id });
    if let Some(checkout) = o.ucp_checkout.filter(|id| !id.is_empty()) {
        payload["ucpCheckout"] = Value::from(checkout);
    }
    let mut attempt = 1;
    let ad: AdRow = loop {
        let reference = new_ad_reference()
            .map_err(|_| AdError::Other("ads: no random bytes for a reference".to_owned()))?;
        let made = sqlx::query_as(concat!(
            r#"INSERT INTO "ListingAd" (id, "listingId", "creativeId", "sellerId", "bookedByKeyId", via, status, "durationSec",
                   amount, asset, network, "payTo", "paymentId", "authFrom", "authNonce", "authValidBefore", signature,
                   "payloadJson", impressions, clicks, "createdAt", "updatedAt")
               VALUES ($1, $2, $3, $4, $5, 'bank', 'awaiting_transfer', $6, $7, 'VND', 'vietqr', $8, $9, $4, $10, $11, '', $12, 0, 0, $13, $14)
               RETURNING "#,
            ad_columns!()
        ))
        .bind(cuid())
        .bind((kind == OrderKind::Listing).then_some(&target))
        .bind((kind == OrderKind::Creative).then_some(&target))
        .bind(&seller_id)
        .bind(format!("dashboard:{profile_id}"))
        .bind(period.seconds())
        .bind(period.price_vnd().to_string())
        .bind(cfg.bank_name)
        .bind(format!("bank:{reference}"))
        .bind(&reference)
        .bind(later(o.now, BANK_ORDER_TTL_MS).to_string())
        .bind(&payload)
        .bind(o.now)
        .bind(DbTime::now())
        .fetch_one(cx.db.one_write())
        .await
        .map_err(DbError::from);
        match made {
            // A used reference: `paymentId` is unique. Five in a row are no accident.
            Err(error) if error.kind() == DbErrorKind::UniqueViolation && attempt < 5 => {
                attempt += 1;
            }
            made => break made?,
        }
    };
    log_info(
        "ads_bank_order",
        context([
            ("adId", &ad.id),
            ("sellerId", &seller_id),
            ("period", period.as_str()),
            ("kind", kind.as_str()),
        ]),
    );
    let answer = order_view(&ad, o.now, Some(&cfg));
    notify_admins(cx, AlertKind::New, ad);
    Ok(Ok(answer))
}

/// Why an order did not change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Closed {
    /// Also for another shop's order.
    NotFound,
    OrderClosed,
    /// The order is open, but others kept writing it: to be tried again.
    Busy,
}

impl Closed {
    #[must_use]
    pub const fn status(self) -> u16 {
        match self {
            Self::NotFound => 404,
            Self::OrderClosed => 409,
            Self::Busy => 503,
        }
    }
}

/// The shop cancels its own order while it awaits the transfer, also a lapsed one.
///
/// # Errors
/// Those of the database.
pub async fn cancel_bank_order(
    cx: &Cx,
    id: &str,
    seller_id: &str,
    now: DbTime,
) -> Result<Result<BankOrderView, Closed>, DbError> {
    let (cx, db) = (cx.clone(), cx.db.clone());
    let (id, seller_id) = (id.to_owned(), seller_id.to_owned());
    db.run_to_end(async move { cancel(&cx, &id, &seller_id, now).await })
        .await
}

async fn cancel(
    cx: &Cx,
    id: &str,
    seller_id: &str,
    now: DbTime,
) -> Result<Result<BankOrderView, Closed>, DbError> {
    let Some(ad) = own_order(&cx.db, id, seller_id).await? else {
        return Ok(Err(Closed::NotFound));
    };
    if ad.status != BANK_AWAITING {
        return Ok(Err(Closed::OrderClosed));
    }
    let done = sqlx::query(
        r#"UPDATE "ListingAd" SET status = 'cancelled', "failReason" = 'cancelled_by_shop', "updatedAt" = $3
           WHERE id = $1 AND "sellerId" = $2 AND status = 'awaiting_transfer'"#,
    )
    .bind(id)
    .bind(seller_id)
    .bind(DbTime::now())
    .execute(cx.db.one_write())
    .await?;
    // An admin was faster.
    if done.rows_affected() == 0 {
        return Ok(Err(Closed::OrderClosed));
    }
    Ok(Ok(view(cx, &read_again(&cx.db, id).await?, now)))
}

/// "I've paid": writes down when the shop said so and tells the admins, once. ⛔ It starts nothing. The flag says that it was said before.
///
/// # Errors
/// Those of the database.
pub async fn mark_payer_paid(
    cx: &Cx,
    id: &str,
    seller_id: &str,
    now: DbTime,
) -> Result<Result<(BankOrderView, bool), Closed>, DbError> {
    let (cx, db) = (cx.clone(), cx.db.clone());
    let (id, seller_id) = (id.to_owned(), seller_id.to_owned());
    db.run_to_end(async move { payer_paid(&cx, &id, &seller_id, now).await })
        .await
}

async fn payer_paid(
    cx: &Cx,
    id: &str,
    seller_id: &str,
    now: DbTime,
) -> Result<Result<(BankOrderView, bool), Closed>, DbError> {
    // `Some`: nothing is left to write.
    let settled = |ad: &AdRow| {
        if order_status(ad, now) != BankOrderStatus::AwaitingTransfer {
            return Some(Err(Closed::OrderClosed));
        }
        payer_paid_at(ad).map(|_| Ok((view(cx, ad, now), true)))
    };
    for _ in 0..2 {
        let Some(ad) = own_order(&cx.db, id, seller_id).await? else {
            return Ok(Err(Closed::NotFound));
        };
        if let Some(answer) = settled(&ad) {
            return Ok(answer);
        }
        let mut payload = payload_of(&ad.payload_json);
        payload.insert("payerPaidAt".to_owned(), now.to_string().into());
        // Of two presses at once only the one that finds the row as it read it counts, so the admins hear once.
        let done = sqlx::query(
            r#"UPDATE "ListingAd" SET "payloadJson" = $4, "updatedAt" = $5
               WHERE id = $1 AND "sellerId" = $2 AND status = 'awaiting_transfer' AND "updatedAt" = $3"#,
        )
        .bind(id)
        .bind(seller_id)
        .bind(ad.updated_at)
        .bind(Value::Object(payload))
        .bind(DbTime::now())
        .execute(cx.db.one_write())
        .await?;
        let fresh = read_again(&cx.db, id).await?;
        if done.rows_affected() > 0 {
            let answer = view(cx, &fresh, now);
            notify_admins(cx, AlertKind::Paid, fresh);
            return Ok(Ok((answer, false)));
        }
        if let Some(answer) = settled(&fresh) {
            return Ok(answer);
        }
    }
    Ok(Err(Closed::Busy))
}

// ── The admin: the list, Mark paid, Cancel ──

#[derive(Clone, Debug, PartialEq)]
pub struct AdminBankOrder {
    pub id: String,
    pub reference: String,
    pub status: BankOrderStatus,
    pub kind: OrderKind,
    pub target: Option<String>,
    pub target_id: String,
    pub seller_id: String,
    pub shop: Option<String>,
    pub period: BankPeriod,
    pub amount_vnd: f64,
    pub created_at: DbTime,
    pub expires_at: DbTime,
    pub payer_paid_at: Option<DbTime>,
}

/// Every order that a transfer may still land on: those that the shop says it paid, the other open ones, then the lapsed and those that
/// the shop cancelled. The open ones are read on their own, so that closed ones never push them off the list.
///
/// # Errors
/// Those of the database.
pub async fn admin_bank_orders(cx: &Cx, now: DbTime) -> Result<Vec<AdminBankOrder>, DbError> {
    let since = later(now, -BANK_ORDER_TTL_MS - ADMIN_EXPIRED_WINDOW_MS);
    let open = sqlx::query_as(select_ad!(
        r#"WHERE via = 'bank' AND status = 'awaiting_transfer' AND "createdAt" >= $1 ORDER BY "createdAt" DESC, id LIMIT 200"#
    ))
    .bind(since)
    .fetch_all(&cx.db);
    let closed = sqlx::query_as(select_ad!(
        r#"WHERE via = 'bank' AND status = 'cancelled' AND "failReason" = ANY($2) AND "createdAt" >= $1 ORDER BY "createdAt" DESC, id LIMIT 100"#
    ))
    .bind(since)
    .bind(PAYABLE_CANCELLED)
    .fetch_all(&cx.db);
    let (mut rows, closed): (Vec<AdRow>, Vec<AdRow>) = tokio::try_join!(open, closed)?;
    // The newest claim first; `None` is the least, so those without one come after, as read.
    rows.sort_by_key(|ad| std::cmp::Reverse(payer_paid_at(ad)));
    rows.extend(closed);
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let shops = async {
        let ids = distinct(rows.iter().map(|ad| ad.seller_id.as_str()));
        let shops: Vec<(String, String)> =
            sqlx::query_as(r#"SELECT id, name FROM "Seller" WHERE id = ANY($1)"#)
                .bind(ids)
                .fetch_all(&cx.db)
                .await?;
        Ok(shops.into_iter().collect::<HashMap<_, _>>())
    };
    let (names, shops) = tokio::try_join!(TargetNames::of(&cx.db, &rows, None), shops)?;
    let shown = rows.into_iter().map(|ad| {
        let facts = order_facts(&ad, now);
        AdminBankOrder {
            target: names.name(&ad),
            shop: shops.get(&ad.seller_id).cloned(),
            payer_paid_at: payer_paid_at(&ad),
            target_id: ad.listing_id.or(ad.creative_id).unwrap_or_default(),
            seller_id: ad.seller_id,
            id: facts.id,
            reference: facts.reference,
            status: facts.status,
            kind: facts.kind,
            period: facts.period,
            amount_vnd: facts.amount_vnd,
            created_at: facts.created_at,
            expires_at: facts.expires_at,
        }
    });
    Ok(shown.collect())
}

/// What Mark paid did; the route sends it as it is.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkedPaid {
    pub ok: bool,
    /// Another press was first, and nothing changed.
    pub already: bool,
    pub status: String,
    pub starts_at: Option<DbTime>,
    pub ends_at: Option<DbTime>,
}

impl MarkedPaid {
    fn of(ad: AdRow, already: bool) -> Self {
        Self {
            ok: true,
            already,
            status: ad.status,
            starts_at: ad.starts_at,
            ends_at: ad.ends_at,
        }
    }

    /// As another press left the row.
    fn by_another(ad: AdRow) -> Result<Self, Closed> {
        if has_started(&ad) {
            Ok(Self::of(ad, true))
        } else {
            Err(Closed::OrderClosed)
        }
    }
}

fn has_started(ad: &AdRow) -> bool {
    ad.status == ACTIVE || ad.status == REVIEW
}

/// The money is in our account: the ad starts now, or after the target's running one. A second press changes nothing and tells nobody.
/// When the target can no longer run the row goes to `review`, for a refund by hand.
///
/// `admin`: the address of who confirms, for the row. `started`: the ads that the server remembers are out of date
/// (`invalidateAdServeCache`).
///
/// # Errors
/// Those of the database and of the feed's filter.
pub async fn mark_bank_order_paid(
    cx: &Cx,
    id: &str,
    admin: &str,
    now: DbTime,
    started: impl FnOnce() + Send + 'static,
) -> Result<Result<MarkedPaid, Closed>, AdError> {
    let (cx, db) = (cx.clone(), cx.db.clone());
    let (id, admin) = (id.to_owned(), admin.to_owned());
    db.run_to_end(async move { mark_paid(&cx, &id, admin, now, started).await })
        .await
}

async fn mark_paid(
    cx: &Cx,
    id: &str,
    admin: String,
    now: DbTime,
    started: impl FnOnce() + Send,
) -> Result<Result<MarkedPaid, Closed>, AdError> {
    let Some(ad) = order_by_id(&cx.db, id).await? else {
        return Ok(Err(Closed::NotFound));
    };
    if has_started(&ad) || !payable(&ad) {
        return Ok(MarkedPaid::by_another(ad));
    }
    let by = admin.clone();
    let confirmed = move |payload: &Value| {
        let mut payload = payload_of(payload);
        payload.insert("confirmedBy".to_owned(), by.into());
        payload.insert("confirmedAt".to_owned(), now.to_string().into());
        Value::Object(payload)
    };

    // Days may lie between the order and the money: the listing may be sold or hidden by now. A creative is looked at in `activate_row`.
    if let Some(listing) = named(ad.listing_id.as_ref())
        && check_ad_listing(cx, listing, &ad.seller_id).await?.is_err()
    {
        let done = sqlx::query(update_payable!(
            r#"status = 'review', "failReason" = $3, "payloadJson" = $4"#
        ))
        .bind(id)
        .bind(PAYABLE_CANCELLED)
        .bind(LISTING_GONE_PAID)
        .bind(confirmed(&ad.payload_json))
        .bind(DbTime::now())
        .execute(cx.db.one_write())
        .await?;
        let row = read_again(&cx.db, id).await?;
        if done.rows_affected() == 0 {
            return Ok(MarkedPaid::by_another(row));
        }
        log_error(
            info("ads: paid by bank for a listing that can no longer run"),
            context([
                ("op", "ads.bank.listing-gone-paid"),
                ("adId", id),
                ("listingId", listing),
            ]),
        );
        return Ok(Ok(MarkedPaid::of(row, false)));
    }

    let from = book::From::Bank {
        payable_cancelled: PAYABLE_CANCELLED,
    };
    let paid = move |payload: &Value| Paid {
        payload: Some(confirmed(payload)),
        ..Paid::default()
    };
    let (ad, won) = activate_row(cx, id, from, paid, Some(now)).await?;
    if !won {
        return Ok(MarkedPaid::by_another(ad));
    }
    log_info(
        "ads_bank_paid",
        context([("adId", id), ("admin", &admin), ("status", &ad.status)]),
    );
    if ad.status == ACTIVE {
        started();
        notify_ad_live(cx, &ad, now);
    }
    Ok(Ok(MarkedPaid::of(ad, false)))
}

/// eno closes an order for good: no transfer is honoured on it. The flag says that it was closed before.
///
/// # Errors
/// Those of the database.
pub async fn admin_cancel_bank_order(
    cx: &Cx,
    id: &str,
    admin: &str,
) -> Result<Result<bool, Closed>, DbError> {
    let (own, id, admin) = (cx.db.clone(), id.to_owned(), admin.to_owned());
    cx.db
        .run_to_end(async move { admin_cancel(&own, &id, &admin).await })
        .await
}

async fn admin_cancel(db: &Db, id: &str, admin: &str) -> Result<Result<bool, Closed>, DbError> {
    let Some(ad) = order_by_id(db, id).await? else {
        return Ok(Err(Closed::NotFound));
    };
    if !payable(&ad) {
        let closed = ad.status == BANK_CANCELLED;
        return Ok(if closed {
            Ok(true)
        } else {
            Err(Closed::OrderClosed)
        });
    }
    // Who closed it, and what it was before.
    let mut payload = payload_of(&ad.payload_json);
    let now = DbTime::now();
    payload.insert("cancelledBy".to_owned(), admin.into());
    payload.insert("cancelledAt".to_owned(), now.to_string().into());
    if let Some(before) = ad.fail_reason.filter(|reason| !reason.is_empty()) {
        payload.insert("before".to_owned(), before.into());
    }
    let done = sqlx::query(update_payable!(
        r#"status = 'cancelled', "failReason" = $3, "payloadJson" = $4"#
    ))
    .bind(id)
    .bind(PAYABLE_CANCELLED)
    .bind(CANCELLED_BY_ENO)
    .bind(Value::Object(payload))
    .bind(now)
    .execute(db.one_write())
    .await?;
    if done.rows_affected() > 0 {
        log_info(
            "ads_bank_cancelled",
            context([("adId", id), ("admin", admin)]),
        );
        return Ok(Ok(false));
    }
    let status: Option<String> =
        sqlx::query_scalar(r#"SELECT status FROM "ListingAd" WHERE id = $1"#)
            .bind(id)
            .fetch_optional(db)
            .await?;
    // A Mark paid was faster: the ad runs.
    Ok(if status.as_deref() == Some(BANK_CANCELLED) {
        Ok(true)
    } else {
        Err(Closed::OrderClosed)
    })
}

// ── Who hears of it, after the answer ──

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

/// A line in the bell, and what the push says too.
struct Notice {
    title: String,
    body: String,
    url: &'static str,
    tag: String,
}

impl Notice {
    async fn ring(&self, db: &Db, to: Uuid) -> Result<(), DbError> {
        sqlx::query(
            r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, "actorName", url, read, "createdAt")
               VALUES ($1, $2, 'system', $3, $4, $5, $6, false, $7)"#,
        )
        .bind(cuid())
        .bind(to)
        .bind(&self.title)
        .bind(&self.body)
        .bind(Edition::Marketplace.site_name())
        .bind(self.url)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?;
        Ok(())
    }

    async fn push(&self, cx: &Cx, to: Uuid) -> Result<(), DbError> {
        let input = PushInput {
            title: PushText::Plain(self.title.clone()),
            body: Some(PushText::Plain(self.body.clone())),
            url: Some(self.url.to_owned()),
            tag: Some(self.tag.clone()),
            badge: None,
            silent: None,
            ring: None,
        };
        send_push_to_profile(cx, to, input, &PushDelivery::default()).await?;
        Ok(())
    }
}

/// `queued`: it starts when the target's running ad ends.
const fn live_notice(locale: Locale2, queued: bool) -> (&'static str, &'static str) {
    match (locale, queued) {
        (Locale2::En, false) => (
            "Your ad is live",
            "We received your transfer. See how it does in Ads.",
        ),
        (Locale2::En, true) => (
            "Your ad is live",
            "We received your transfer. It starts when your current ad ends.",
        ),
        (Locale2::Vi, false) => (
            "Quảng cáo của bạn đã chạy",
            "Chúng tôi đã nhận chuyển khoản của bạn. Xem kết quả trong mục Quảng cáo.",
        ),
        (Locale2::Vi, true) => (
            "Quảng cáo của bạn đã chạy",
            "Chúng tôi đã nhận chuyển khoản của bạn. Quảng cáo bắt đầu khi quảng cáo hiện tại kết thúc.",
        ),
    }
}

/// Tells the shop's owner, in their language. A notice that fails never undoes the payment.
fn notify_ad_live(cx: &Cx, ad: &AdRow, now: DbTime) {
    let queued = ad.starts_at.is_some_and(|starts| starts > now);
    let (own, id, seller_id) = (cx.clone(), ad.id.clone(), ad.seller_id.clone());
    cx.db
        .spawn_tracked("ads.bank.notify", NOTICE_LIMIT, async move {
            if let Err(error) = tell_owner(&own, &id, &seller_id, queued).await {
                let context = context([("op", "ads.bank.notify"), ("adId", &id)]);
                log_error(info(error), context);
            }
        });
}

async fn tell_owner(cx: &Cx, id: &str, seller_id: &str, queued: bool) -> Result<(), DbError> {
    let owner: Option<(Option<Uuid>, Option<String>)> = sqlx::query_as(
        r#"SELECT s."ownerId", p.locale FROM "Seller" s LEFT JOIN "Profile" p ON p.id = s."ownerId" WHERE s.id = $1"#,
    )
    .bind(seller_id)
    .fetch_optional(&cx.db)
    .await?;
    let Some((Some(owner), locale)) = owner else {
        return Ok(());
    };
    let (title, body) = live_notice(pick_locale(locale.as_deref()), queued);
    let notice = Notice {
        title: title.to_owned(),
        body: body.to_owned(),
        url: SHOP_ADS_URL,
        tag: format!("ad-live-{id}"),
    };
    notice.ring(&cx.db, owner).await?;
    if let Err(error) = notice.push(cx, owner).await {
        log_error(info(error), context([("op", "ads.bank.push")]));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AlertKind {
    New,
    /// The shop says that it paid.
    Paid,
}

impl AlertKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Paid => "paid",
        }
    }
}

/// What the admins look for on the statement, in English as all of the admin's pages.
fn admin_order_alert(kind: AlertKind, ad: &AdRow) -> (String, String) {
    let amount = format_money_full(number::from_text(&ad.amount), "₫", MoneyLocale::En);
    let period = match period_of(ad) {
        BankPeriod::Week => "a week",
        BankPeriod::Month => "a month",
        BankPeriod::Quarter => "a quarter",
    };
    let what = match OrderKind::of(ad) {
        OrderKind::Listing => "listing ad",
        OrderKind::Creative => "own ad",
    };
    let reference = &ad.auth_nonce;
    let bank = match ad.pay_to.as_str() {
        "" => "the bank",
        bank => bank,
    };
    match kind {
        AlertKind::New => (
            format!("New ad order {reference}"),
            format!(
                "{amount} for {period} ({what}). When the transfer is in {bank}, press Mark paid."
            ),
        ),
        AlertKind::Paid => (
            format!("Shop says it paid {reference}"),
            format!(
                "{amount} for {period} ({what}). Check {bank} for \"{reference}\", then press Mark paid."
            ),
        ),
    }
}

/// Tells eno: a bell and a push for each admin, and a mail to each admin's address, whether or not somebody has a profile with it. Each on
/// its own, so that one that fails never silences the rest.
fn notify_admins(cx: &Cx, kind: AlertKind, ad: AdRow) {
    let AdminEmails(emails) = AdminEmails::from_config(&cx.config);
    if emails.is_empty() {
        return;
    }
    let own = cx.clone();
    cx.db
        .spawn_tracked("ads.bank.notifyAdmins", NOTICE_LIMIT, async move {
            if let Err(error) = tell_admins(&own, emails, kind, &ad).await {
                let kind = kind.as_str();
                let context = context([
                    ("op", "ads.bank.notifyAdmins"),
                    ("adId", &ad.id),
                    ("kind", kind),
                ]);
                log_error(info(error), context);
            }
        });
}

async fn tell_admins(
    cx: &Cx,
    emails: Vec<String>,
    kind: AlertKind,
    ad: &AdRow,
) -> Result<(), DbError> {
    let (title, body) = admin_order_alert(kind, ad);
    let notice = Notice {
        title,
        body,
        url: ADMIN_ADS_URL,
        tag: format!("ad-order-{}-{}", kind.as_str(), ad.id),
    };
    // As Prisma compares without regard to capitals: `%`, `_` and `\` in an address keep their meaning.
    let admins: Vec<Uuid> =
        sqlx::query_scalar(r#"SELECT id FROM "Profile" WHERE email ILIKE ANY($1) ORDER BY id"#)
            .bind(&emails)
            .fetch_all(&cx.db)
            .await?;
    // The mails go first: a slow push uses up the time of this notice, not theirs.
    let site = cx.config.get("NEXT_PUBLIC_APP_URL");
    let site = site.unwrap_or("https://eno.vn");
    let link = format!("{}{ADMIN_ADS_URL}", site.strip_suffix('/').unwrap_or(site));
    let body = &notice.body;
    let html = format!(
        r#"<p>{}</p><p><a href="{}">Open Admin › Ads</a></p>"#,
        escape(body),
        escape(&link)
    );
    let mail = MailMessage {
        subject: notice.title.clone(),
        html,
        text: Some(format!("{body}\n\n{link}")),
        ..MailMessage::default()
    };
    for to in emails {
        let (own, mail) = (cx.clone(), MailMessage { to, ..mail.clone() });
        cx.db
            .spawn_tracked("ads.bank.adminMail", NOTICE_LIMIT, async move {
                // It writes its own line when it fails.
                send_mail(&own, &mail).await;
            });
    }

    for admin in admins {
        if let Err(error) = notice.ring(&cx.db, admin).await {
            let context = context([("op", "ads.bank.adminBell"), ("adId", &ad.id)]);
            log_error(info(error), context);
        }
        if let Err(error) = notice.push(cx, admin).await {
            log_error(info(error), context([("op", "ads.bank.adminPush")]));
        }
    }
    Ok(())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "bank_tests.rs"]
mod tests;
