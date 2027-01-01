//! `src/lib/ucp/checkout.ts`; unit `shared:lib/ucp#2`, note `shared-lib_ucp-2.md`.
//!
//! The checkout of the Universal Commerce Protocol for the one thing eno.vn sells itself: an ad on a listing. One line, quantity 1, item
//! `ad:<listingId>:week|month|quarter`. It is never paid through the API: the answer names a page of eno.vn (`continue_url`), where the
//! listing's shop signs in, presses Pay and gets a bank order ([`create_bank_order`]).
//!
//! ⛔ A session is a quote in the key-value store and nothing more: making one writes no order, alerts nobody and needs no sign-in. It
//! belongs to the platform that made it; a call that names another profile finds nothing. ⛔ The status is the bank order's, read every time:
//! `completed` only when it is paid. ⛔ One slot decides a session's fate, taken once: Pay's claim, which becomes the order, or Cancel's
//! mark. With an order in it the session is frozen, and both records live as long as the order's money can still be matched.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_ads::{
    bank::{
        BankOrderStatus, BankOrderView, NewOrder, OrderRefusalCode, create_bank_order,
        get_bank_order, order_status, payable,
    },
    bank_config::bank_config,
    bank_periods::{BANK_AWAITING, BANK_ORDER_DAYS, BankPeriod},
    book::{AdError, AdRow},
};
use eno_base::log::ErrorInfo;
#[cfg(not(test))]
use eno_base::log::log_error;
use eno_core::cx::{self, Cx};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_oauth::protected_resource::Site;
use js_compat::{base64, date, number, text};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value, json};
use uuid::Uuid;

#[cfg(not(test))]
use crate::ucp_ad_item::ad_target;
use crate::{
    ucp_ad_item::{Lang, ad_title, ad_variant_id, parse_ad_id, period_title},
    ucp_agent::{CHECKOUT_VERSION, UCP_CHECKOUT},
    ucp_vietqr_handler::{payment_refusal, vietqr_checkout_handlers},
};
// In the tests the log is caught, and only the replay of the scenarios takes a listing's row for the target; the routes ask the real `ad_target`.
#[cfg(test)]
use tests::stand_in::{ad_target, log_error};

const DAY_SEC: i64 = 86_400;
const UNLINKED_TTL_SEC: i64 = DAY_SEC;
/// An order lapses, an admin may still mark it paid for 30 days, and the longest ad then runs: a linked checkout answers for all of it,
/// and a week more.
const LINKED_TTL_SEC: i64 = (BANK_ORDER_DAYS + 30 + BankPeriod::Quarter.days() + 7) * DAY_SEC;
/// A press that died frees the slot after this long.
const CLAIM_TTL: Duration = Duration::from_secs(300);
/// How long after an order was made an admin may still mark it paid.
const MATCH_WINDOW_MS: i64 = (BANK_ORDER_DAYS + 30) * DAY_SEC * 1000;

/// What a platform reads. Its keys keep their order.
pub type Reply = Map<String, Value>;

/// `ucp:chk:{id}`, for both apps. The dates are texts of [`DbTime`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    /// 1. Any other is no session.
    #[serde(default)]
    pub v: u8,
    pub id: String,
    pub profile: String,
    pub listing_id: String,
    #[serde(with = "period_word")]
    pub period: BankPeriod,
    pub title: String,
    pub image: Option<String>,
    #[serde(with = "lang_word")]
    pub lang: Lang,
    pub created_at: String,
    pub expires_at: String,
}

/// `ucp:chk:{id}:order`: the one slot, for both apps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum Link {
    /// A shop's press of Pay, while it makes the order.
    Pending {
        pending: bool,
        seller_id: String,
        at: String,
        token: String,
    },
    Order(Box<LinkedOrder>),
    Canceled {
        canceled: bool,
        at: String,
    },
}

/// The durable record of a checkout with an order: the line as Pay saw it, and a copy of the session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedOrder {
    pub order_id: String,
    pub seller_id: String,
    pub listing_id: String,
    #[serde(with = "period_word")]
    pub period: BankPeriod,
    pub title: String,
    pub session: Session,
}

impl Link {
    fn order(&self) -> Option<&LinkedOrder> {
        match self {
            Self::Order(order) => Some(order),
            _ => None,
        }
    }

    fn owner(&self) -> Option<&str> {
        match self {
            Self::Pending { seller_id, .. } => Some(seller_id),
            Self::Order(order) => Some(&order.seller_id),
            Self::Canceled { .. } => None,
        }
    }
}

mod period_word {
    use super::{BankPeriod, Deserialize, Serializer};
    use serde::{Deserializer, de::Error};

    pub(super) fn serialize<S: Serializer>(p: &BankPeriod, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(p.as_str())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<BankPeriod, D::Error> {
        let word = String::deserialize(d)?;
        BankPeriod::parse(&word).ok_or_else(|| D::Error::custom("no period of an ad"))
    }
}

mod lang_word {
    use super::{Deserialize, Lang, Serializer};
    use serde::Deserializer;

    pub(super) fn serialize<S: Serializer>(lang: &Lang, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(match lang {
            Lang::Vi => "vi",
            Lang::En => "en",
        })
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Lang, D::Error> {
        // Whatever is not `vi` is shown in English, as in TypeScript.
        Ok(match String::deserialize(d)?.as_str() {
            "vi" => Lang::Vi,
            _ => Lang::En,
        })
    }
}

/// `CheckoutError`: the platform hears it, with status 200.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
    pub message: &'static str,
    pub path: &'static str,
}

#[derive(Debug)]
pub enum CheckoutFailure {
    Refused(Refusal),
    Internal(AdError),
}

impl From<Refusal> for CheckoutFailure {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

impl From<AdError> for CheckoutFailure {
    fn from(error: AdError) -> Self {
        Self::Internal(error)
    }
}

impl From<DbError> for CheckoutFailure {
    fn from(error: DbError) -> Self {
        Self::Internal(error.into())
    }
}

impl From<cx::Error> for CheckoutFailure {
    fn from(error: cx::Error) -> Self {
        Self::Internal(match error {
            cx::Error::Db(error) => error.into(),
            error => AdError::Other(error.to_string()),
        })
    }
}

fn session_key(id: &str) -> String {
    format!("ucp:chk:{id}")
}

fn link_key(id: &str) -> String {
    format!("ucp:chk:{id}:order")
}

/// `^chk_[A-Za-z0-9_-]{22}$`
fn is_id(id: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    id.strip_prefix("chk_")
        .is_some_and(|rest| rest.len() == 22 && rest.bytes().all(known))
}

/// `N` bytes from the system, for a URL. Waits in the moments after a machine starts, before it has any.
fn random<const N: usize>() -> String {
    let mut bytes = [0; N];
    while getrandom::fill(&mut bytes).is_err() {}
    base64::encode_url(&bytes)
}

/// The page where the shop pays.
#[must_use]
pub fn continue_url(site: &Site, id: &str) -> String {
    format!("{}/dashboard/ads/pay/{id}", site.issuer)
}

/// So many seconds later. A date past the calendar stays what it was.
fn later(time: DbTime, seconds: i64) -> DbTime {
    DbTime::from_millis(time.millis().saturating_add(seconds * 1000)).unwrap_or(time)
}

/// A date of a [`Session`]: only this module and its twin write them.
fn moment(iso: &str) -> Result<DbTime, AdError> {
    let ms = date::parse(iso).ok().filter(|ms| !ms.is_nan());
    ms.and_then(|ms| DbTime::from_millis(ms as i64))
        .ok_or_else(|| AdError::Other("ucp: a stored date is no date".to_owned()))
}

const fn seconds(n: i64) -> Duration {
    Duration::from_secs(n.unsigned_abs())
}

/// The session's own remaining life.
fn remaining(s: &Session, now: DbTime) -> Result<Duration, AdError> {
    let left = moment(&s.expires_at)?.millis() - now.millis();
    Ok(seconds(left.div_euclid(1000).max(1)))
}

/// The session with the life of a checkout that has an order.
fn stretched(s: &Session, now: DbTime) -> Session {
    Session {
        expires_at: later(now, LINKED_TTL_SEC).to_string(),
        ..s.clone()
    }
}

// ── What a request asks for ──

const NO_LISTING: Refusal = Refusal {
    code: "item_unavailable",
    message: "No live listing on eno.vn can carry this ad.",
    path: "$.line_items[0].item.id",
};

fn lang_of(context: Option<&Value>) -> Lang {
    let language = context.and_then(|context| context.get("language")?.as_str());
    if language.is_some_and(|language| text::to_lower_case(language).starts_with("vi")) {
        Lang::Vi
    } else {
        Lang::En
    }
}

/// The one line that a request may carry.
fn parse_line(body: &Value) -> Result<(String, BankPeriod), Refusal> {
    let Some([line]) = body
        .get("line_items")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
    else {
        return Err(Refusal {
            code: "invalid_line_items",
            message: "A checkout here holds exactly one line: an eno.vn ad (item id ad:<listingId>:week|month|quarter).",
            path: "$.line_items",
        });
    };
    let quantity = line.get("quantity").filter(|quantity| !quantity.is_null());
    if quantity.is_some_and(|quantity| quantity.as_f64() != Some(1.0)) {
        return Err(Refusal {
            code: "invalid_quantity",
            message: "An ad is bought one at a time: quantity 1.",
            path: "$.line_items[0].quantity",
        });
    }
    let id = line.get("item").and_then(|item| item.get("id")?.as_str());
    let Some((listing_id, period)) = id.and_then(parse_ad_id) else {
        return Err(Refusal {
            message: "Only eno.vn ads are sold through checkout (item id ad:<listingId>:week|month|quarter). Goods are bought from their seller on eno.vn, who is paid directly.",
            ..NO_LISTING
        });
    };
    let period = period.ok_or(Refusal {
        message: "Name the period in the item id: ad:<listingId>:week, :month or :quarter.",
        ..NO_LISTING
    })?;
    Ok((listing_id, period))
}

// ── What is stored ──

async fn load_link(db: &Db, id: &str) -> Result<Option<Link>, DbError> {
    db.kv().get(&link_key(id)).await
}

/// The session; once an order exists, the link's copy when the session's own record is gone.
async fn load_any(db: &Db, id: &str) -> Result<Option<Session>, DbError> {
    if !is_id(id) {
        return Ok(None);
    }
    let session: Option<Session> = db.kv().get(&session_key(id)).await?;
    if let Some(session) = session.filter(|s| s.v == 1) {
        return Ok(Some(session));
    }
    Ok(match load_link(db, id).await? {
        Some(Link::Order(order)) if order.session.v == 1 => Some(order.session),
        _ => None,
    })
}

async fn load(db: &Db, id: &str, profile: &str) -> Result<Option<Session>, DbError> {
    let session = load_any(db, id).await?;
    Ok(session.filter(|s| s.profile == profile))
}

/// An order as a row of the ads. The functions of `scripts/rust-login-checkout.sql` give what a checkout looks at, and that is all this login
/// may read of an order: the rest is blank.
macro_rules! select_order {
    ($from:literal) => {
        concat!(
            r#"SELECT id, NULL::text AS "listingId", NULL::text AS "creativeId", "sellerId", '' AS "bookedByKeyId", 'bank' AS via, status, NULL::timestamp AS "startsAt", NULL::timestamp AS "endsAt", 0 AS "durationSec", amount, '' AS asset, '' AS network, '' AS "payTo", '' AS "paymentId", '' AS "authFrom", '' AS "authNonce", '' AS "authValidBefore", '' AS signature, jsonb_build_object('period', period) AS "payloadJson", NULL::text AS "txHash", NULL::jsonb AS "settlementJson", "failReason", 0 AS impressions, 0 AS clicks, "createdAt", "createdAt" AS "updatedAt" FROM "#,
            $from
        )
    };
}

/// The bank orders that this checkout made, the newest first, found by the tag that [`create_bank_order`] puts on them. `awaiting`: only
/// those of this shop that nobody closed.
async fn orders_made_by(
    db: &Db,
    s: &Session,
    awaiting: Option<&str>,
) -> Result<Vec<AdRow>, AdError> {
    let mut rows: Vec<AdRow> = sqlx::query_as(select_order!(
        r#"public.orders_of_checkout($1, $2, $3) ORDER BY "createdAt" DESC, id"#
    ))
    .bind(&s.id)
    .bind(&s.listing_id)
    .bind(moment(&s.created_at)?)
    .fetch_all(db)
    .await?;
    if let Some(seller) = awaiting {
        rows.retain(|ad| ad.seller_id == seller && ad.status == BANK_AWAITING);
    }
    rows.truncate(5);
    Ok(rows)
}

/// ⛔ A lost link is found again. A press may have made its order and died before linking it, and its claim then lapses: a read or a
/// Cancel must not take that for "no order". So whenever the slot holds none, the order with this checkout's tag is looked for, and linked.
async fn current_link(db: &Db, s: &Session, now: DbTime) -> Result<Option<Link>, AdError> {
    let link = load_link(db, &s.id).await?;
    if matches!(link, Some(Link::Order(_) | Link::Canceled { .. })) {
        return Ok(link);
    }
    let Some(row) = orders_made_by(db, s, None).await?.into_iter().next() else {
        return Ok(link);
    };
    let period = row.payload_json.get("period").and_then(Value::as_str);
    let healed = Link::Order(Box::new(LinkedOrder {
        order_id: row.id,
        seller_id: row.seller_id,
        listing_id: s.listing_id.clone(),
        period: period.and_then(BankPeriod::parse).unwrap_or(s.period),
        title: s.title.clone(),
        session: stretched(s, now),
    }));
    db.kv()
        .set(&link_key(&s.id), &healed, Some(seconds(LINKED_TTL_SEC)))
        .await?;
    Ok(Some(healed))
}

async fn order_of(db: &Db, id: &str, link: Option<&Link>) -> Result<Option<AdRow>, DbError> {
    let Some(order) = link.and_then(Link::order) else {
        return Ok(None);
    };
    let row = sqlx::query_as(select_order!("public.order_of_checkout($1, $2)"))
        .bind(id)
        .bind(&order.order_id)
        .fetch_optional(db)
        .await?;
    Ok(row)
}

// ── What is answered ──

/// 99000, never 99000.0; what is no number is `null`.
fn amount(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 {
        (n as i64).into()
    } else {
        n.into()
    }
}

fn as_javascript<S: Serializer>(n: &f64, s: S) -> Result<S::Ok, S::Error> {
    amount(*n).serialize(s)
}

/// No order yet, or one that awaits its transfer. Not when the linked order cannot be found: it may have been paid.
fn payable_now(link: Option<&Link>, order: Option<&AdRow>, now: DbTime) -> bool {
    match order {
        Some(order) => order_status(order, now) == BankOrderStatus::AwaitingTransfer,
        None => matches!(link, None | Some(Link::Pending { .. })),
    }
}

/// What the buyer still has to do, in both languages.
struct Handoff {
    severity: &'static str,
    en: &'static str,
    vi: &'static str,
}

const TO_PAY: Handoff = Handoff {
    severity: "requires_buyer_input",
    en: "Open continue_url: the listing's shop signs in on eno.vn and pays by VietQR bank transfer. The ad starts when eno.vn confirms the transfer.",
    vi: "Mở continue_url: cửa hàng sở hữu tin đăng nhập trên eno.vn và thanh toán bằng chuyển khoản VietQR. Quảng cáo chạy khi eno.vn xác nhận tiền đã đến.",
};
const AWAITING: Handoff = Handoff {
    severity: "requires_buyer_input",
    en: "Awaiting the bank transfer: the QR is on continue_url. The ad starts when eno.vn confirms the money.",
    vi: "Đang chờ chuyển khoản: mã QR ở continue_url. Quảng cáo chạy khi eno.vn xác nhận tiền đã đến.",
};
const PAID_AND_GONE: Handoff = Handoff {
    severity: "requires_buyer_review",
    en: "Paid, but the listing is no longer live, so the ad cannot run: eno.vn refunds the transfer by hand.",
    vi: "Đã thanh toán nhưng tin không còn hiển thị nên quảng cáo không chạy được: eno.vn hoàn tiền thủ công.",
};
const LAPSED: Handoff = Handoff {
    severity: "requires_buyer_input",
    en: "This order lapsed or was cancelled without a confirmed transfer. Money already sent is still matched by eno.vn by hand; otherwise start a new checkout.",
    vi: "Đơn đã hết hạn hoặc bị hủy mà chưa xác nhận chuyển khoản. Tiền đã chuyển vẫn được eno.vn đối soát thủ công; nếu chưa chuyển, hãy tạo thanh toán mới.",
};

enum Status<'a> {
    Escalated(&'static Handoff),
    Completed(&'a AdRow),
    Canceled,
}

fn status_of<'a>(link: Option<&Link>, order: Option<&'a AdRow>, now: DbTime) -> Status<'a> {
    if matches!(link, Some(Link::Canceled { .. })) {
        return Status::Canceled;
    }
    let Some(order) = order else {
        return Status::Escalated(&TO_PAY);
    };
    match order_status(order, now) {
        BankOrderStatus::AwaitingTransfer => Status::Escalated(&AWAITING),
        BankOrderStatus::Active => Status::Completed(order),
        BankOrderStatus::Review => Status::Escalated(&PAID_AND_GONE),
        // Money that was sent can still be matched, until the admin's window ends. Then it is final.
        _ if payable(order) && now.millis() < order.created_at.millis() + MATCH_WINDOW_MS => {
            Status::Escalated(&LAPSED)
        }
        _ => Status::Canceled,
    }
}

/// The checkout as of `now`. With an order the line is the order's, as Pay recorded it, so nothing that a race writes to the session can
/// make it differ from the money due. `cfg_set`: our account is set up, so an ad can be paid.
#[must_use]
pub fn checkout_view(
    site: &Site,
    s: &Session,
    link: Option<&Link>,
    order: Option<&AdRow>,
    now: DbTime,
    cfg_set: bool,
) -> Reply {
    let issuer = &site.issuer;
    let linked = link.and_then(Link::order);
    let (listing_id, period, title) = match linked.filter(|_| order.is_some()) {
        Some(linked) => (&linked.listing_id, linked.period, &linked.title),
        None => (&s.listing_id, s.period, &s.title),
    };
    let price = order.map_or_else(
        || period.price_vnd().into(),
        |order| amount(number::from_text(&order.amount)),
    );
    let totals =
        json!([{ "type": "subtotal", "amount": price }, { "type": "total", "amount": price }]);
    let handlers = if payable_now(link, order, now) && cfg_set {
        vietqr_checkout_handlers()
    } else {
        json!({})
    };
    let mut item = json!({
        "id": ad_variant_id(listing_id, period),
        "title": format!("{} ({})", ad_title(title, s.lang), period_title(period, s.lang)),
        "price": price,
    });
    if let Some(image) = s.image.as_deref().filter(|image| !image.is_empty()) {
        item["image_url"] = image.into();
    }
    let status = status_of(link, order, now);
    let word = match status {
        Status::Escalated(_) => "requires_escalation",
        Status::Completed(_) => "completed",
        Status::Canceled => "canceled",
    };
    let expires_at = linked
        .map(|linked| &linked.session.expires_at)
        .filter(|at| !at.is_empty())
        .unwrap_or(&s.expires_at);

    let mut out = Reply::new();
    let mut put = |name: &str, value: Value| out.insert(name.to_owned(), value);
    put(
        "ucp",
        json!({
            "version": CHECKOUT_VERSION,
            "capabilities": { UCP_CHECKOUT: [{ "version": CHECKOUT_VERSION }] },
            "payment_handlers": handlers,
        }),
    );
    put("id", s.id.as_str().into());
    put("status", word.into());
    put("currency", "VND".into());
    put(
        "line_items",
        json!([{ "id": "li_1", "item": item, "quantity": 1, "totals": totals }]),
    );
    put("totals", totals);
    put(
        "links",
        json!([
            { "type": "terms_of_service", "url": format!("{issuer}/terms") },
            { "type": "privacy_policy", "url": format!("{issuer}/privacy") },
            { "type": "refund_policy", "url": format!("{issuer}/advertising-policy"), "title": "Advertising policy (refunds)" },
        ]),
    );
    put("expires_at", expires_at.as_str().into());
    match status {
        Status::Escalated(todo) => {
            let content = match s.lang {
                Lang::Vi => todo.vi,
                Lang::En => todo.en,
            };
            put(
                "messages",
                json!([{ "type": "error", "code": "buyer_handoff", "severity": todo.severity, "content": content }]),
            );
            put("continue_url", continue_url(site, &s.id).into());
        }
        Status::Completed(order) => {
            let url = format!("{issuer}/dashboard/ads");
            put("order", json!({ "id": order.id, "permalink_url": url }));
        }
        Status::Canceled => {}
    }
    out
}

/// One more message. A view without any gets the list as its last key.
fn with_message(mut view: Reply, message: Value) -> Reply {
    let messages = view.entry("messages").or_insert_with(|| json!([]));
    if let Value::Array(messages) = messages {
        messages.push(message);
    }
    view
}

fn error_message(code: &str, severity: &str, content: &str) -> Value {
    json!({ "type": "error", "code": code, "severity": severity, "content": content })
}

/// [`checkout_view`] with our address and account.
fn view(cx: &Cx, s: &Session, link: Option<&Link>, order: Option<&AdRow>, now: DbTime) -> Reply {
    let cfg = bank_config(&|name| cx.config.get(name).map(str::to_owned));
    let site = Site::from_config(&cx.config);
    checkout_view(&site, s, link, order, now, cfg.is_some())
}

// ── The operations of the protocol ──

/// A new quote, for a day. The one write is its last step, so a visitor who leaves breaks nothing.
///
/// # Errors
/// A refusal that the platform hears, or what failed.
pub async fn create_checkout(
    cx: &Cx,
    body: &Value,
    profile: &str,
    now: DbTime,
) -> Result<Reply, CheckoutFailure> {
    let (listing_id, period) = parse_line(body)?;
    let target = ad_target(cx, &listing_id).await?.ok_or(NO_LISTING)?;
    let s = Session {
        v: 1,
        id: format!("chk_{}", random::<16>()),
        profile: profile.to_owned(),
        listing_id: target.listing_id,
        period,
        title: target.title,
        image: target.image,
        lang: lang_of(body.get("context")),
        created_at: now.to_string(),
        expires_at: later(now, UNLINKED_TTL_SEC).to_string(),
    };
    let ttl = Some(seconds(UNLINKED_TTL_SEC));
    cx.db.kv().set(&session_key(&s.id), &s, ttl).await?;
    Ok(view(cx, &s, None, None, now))
}

/// `None`, here and below: this platform has no such checkout.
///
/// # Errors
/// What failed.
pub async fn get_checkout(
    cx: &Cx,
    id: &str,
    profile: &str,
    now: DbTime,
) -> Result<Option<Reply>, CheckoutFailure> {
    let Some(s) = load(&cx.db, id, profile).await? else {
        return Ok(None);
    };
    let link = current_link(&cx.db, &s, now).await?;
    let order = order_of(&cx.db, id, link.as_ref()).await?;
    Ok(Some(view(cx, &s, link.as_ref(), order.as_ref(), now)))
}

/// Another period or another listing, while there is no order.
///
/// # Errors
/// A refusal that the platform hears, or what failed.
pub async fn update_checkout(
    cx: &Cx,
    id: &str,
    body: &Value,
    profile: &str,
    now: DbTime,
) -> Result<Option<Reply>, CheckoutFailure> {
    let (own, id, body, profile) = (cx.clone(), id.to_owned(), body.clone(), profile.to_owned());
    let work = async move { update(&own, &id, &body, &profile, now).await };
    cx.db.run_to_end(work).await
}

async fn update(
    cx: &Cx,
    id: &str,
    body: &Value,
    profile: &str,
    now: DbTime,
) -> Result<Option<Reply>, CheckoutFailure> {
    let db = &cx.db;
    loop {
        let Some(s) = load(db, id, profile).await? else {
            return Ok(None);
        };
        let link = current_link(db, &s, now).await?;
        if let Some(link) = &link {
            let said = if matches!(link, Link::Pending { .. }) {
                // Perhaps another shop's press that will be refused: "again", not "never".
                let content = "A payment is starting for this checkout; retry shortly.";
                error_message("checkout_busy", "recoverable", content)
            } else {
                let content =
                    "This checkout can no longer change: its order exists or it was canceled.";
                error_message("checkout_locked", "unrecoverable", content)
            };
            let order = order_of(db, id, Some(link)).await?;
            let view = view(cx, &s, Some(link), order.as_ref(), now);
            return Ok(Some(with_message(view, said)));
        }
        let (listing_id, period) = parse_line(body)?;
        let mut next = Session {
            period,
            ..s.clone()
        };
        if listing_id != s.listing_id {
            let target = ad_target(cx, &listing_id).await?.ok_or(NO_LISTING)?;
            next.listing_id = target.listing_id;
            next.title = target.title;
            next.image = target.image;
        }
        if let Some(context) = body.get("context").filter(|context| context.is_object()) {
            next.lang = lang_of(Some(context));
        }
        let ttl = remaining(&s, now)?;
        // Pay may have claimed the session meanwhile: its order is not written over.
        if load_link(db, id).await?.is_some() {
            continue;
        }
        db.kv().set(&session_key(id), &next, Some(ttl)).await?;
        // ⛔ And once more after the write: a claim that landed before it made its order for the old line, so this answer must not name the
        // new one.
        if load_link(db, id).await?.is_some() {
            continue;
        }
        return Ok(Some(view(cx, &next, None, None, now)));
    }
}

/// The live state, as [`get_checkout`]: no credential is taken. A `payment` that is no `VietQR` transfer is said to be refused, so that no
/// platform believes that it charged a card. ⛔ Only while the checkout can be paid, and never as `recoverable`: a transfer may already be
/// on its way.
///
/// # Errors
/// What failed.
pub async fn complete_checkout(
    cx: &Cx,
    id: &str,
    body: Option<&Value>,
    profile: &str,
    now: DbTime,
) -> Result<Option<Reply>, CheckoutFailure> {
    let Some(s) = load(&cx.db, id, profile).await? else {
        return Ok(None);
    };
    let link = current_link(&cx.db, &s, now).await?;
    let order = order_of(&cx.db, id, link.as_ref()).await?;
    let (link, order) = (link.as_ref(), order.as_ref());
    let view = view(cx, &s, link, order, now);
    if !payable_now(link, order, now) {
        return Ok(Some(view));
    }
    Ok(Some(match payment_refusal(body) {
        None => view,
        Some(refusal) => with_message(
            view,
            json!({
                "type": "error",
                "code": "payment_failed",
                "severity": "requires_buyer_input",
                "path": refusal.path,
                "content": refusal.content,
            }),
        ),
    }))
}

/// Only before there is an order, which is the shop's to cancel on eno.vn, and never twice.
///
/// # Errors
/// What failed.
pub async fn cancel_checkout(
    cx: &Cx,
    id: &str,
    profile: &str,
    now: DbTime,
) -> Result<Option<Reply>, CheckoutFailure> {
    let (own, id, profile) = (cx.clone(), id.to_owned(), profile.to_owned());
    let work = async move { cancel(&own, &id, &profile, now).await };
    cx.db.run_to_end(work).await
}

async fn cancel(
    cx: &Cx,
    id: &str,
    profile: &str,
    now: DbTime,
) -> Result<Option<Reply>, CheckoutFailure> {
    let db = &cx.db;
    let mut retried = false;
    loop {
        let Some(s) = load(db, id, profile).await? else {
            return Ok(None);
        };
        let link = current_link(db, &s, now).await?;
        let order = order_of(db, id, link.as_ref()).await?;
        let shown = view(cx, &s, link.as_ref(), order.as_ref(), now);
        let refuse = |view: Reply, severity: &str, content: &str| {
            let said = error_message("cancel_not_allowed", severity, content);
            Ok(Some(with_message(view, said)))
        };
        if shown["status"] == "canceled" || shown["status"] == "completed" {
            return refuse(shown, "unrecoverable", "This checkout is already final.");
        }
        if matches!(link, Some(Link::Pending { .. })) {
            let content = "A payment is starting for this checkout; retry shortly.";
            return refuse(shown, "recoverable", content);
        }
        if link.is_some() {
            let content =
                "An order exists for this checkout: its shop cancels it, signed in on eno.vn.";
            return refuse(shown, "unrecoverable", content);
        }
        let mark = Link::Canceled {
            canceled: true,
            at: now.to_string(),
        };
        // The slot that Pay claims: only one of the two gets it.
        let ttl = Some(remaining(&s, now)?);
        if db.kv().set_if_absent(&link_key(id), &mark, ttl).await? {
            return Ok(Some(view(cx, &s, Some(&mark), None, now)));
        }
        if retried {
            let content = "This checkout is changing; retry shortly.";
            return refuse(shown, "unrecoverable", content);
        }
        retried = true;
    }
}

// ── The pay page, for somebody who is signed in ──

/// The line, and its order when this shop made it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaySummary {
    pub id: String,
    pub listing_id: String,
    pub title: String,
    pub period: BankPeriod,
    pub image: Option<String>,
    pub canceled: bool,
    #[serde(serialize_with = "as_javascript")]
    pub amount_vnd: f64,
    pub order: Option<BankOrderView>,
    pub own_order: bool,
    /// By another shop. A shop's own claim keeps its Pay button, which shows the order or adopts it.
    pub claimed: bool,
}

/// No check of the profile: this person holds the link, and what they may do is decided at each step.
///
/// # Errors
/// What failed.
pub async fn pay_summary(
    cx: &Cx,
    id: &str,
    seller_id: Option<&str>,
    now: DbTime,
) -> Result<Option<PaySummary>, AdError> {
    let Some(s) = load_any(&cx.db, id).await? else {
        return Ok(None);
    };
    let link = current_link(&cx.db, &s, now).await?;
    let link = link.as_ref();
    let mine = seller_id
        .filter(|seller| !seller.is_empty())
        .filter(|seller| link.and_then(Link::owner) == Some(seller));
    let linked = link.and_then(Link::order);
    let order = match (mine, linked) {
        (Some(seller), Some(linked)) => get_bank_order(cx, &linked.order_id, seller, now).await?,
        _ => None,
    };
    let (listing_id, title, period) = match linked {
        Some(linked) => (&linked.listing_id, &linked.title, linked.period),
        None => (&s.listing_id, &s.title, s.period),
    };
    let canceled = matches!(link, Some(Link::Canceled { .. }));
    Ok(Some(PaySummary {
        listing_id: listing_id.clone(),
        title: title.clone(),
        period,
        canceled,
        amount_vnd: order
            .as_ref()
            .map_or(period.price_vnd() as f64, |view| view.order.amount_vnd),
        order,
        own_order: mine.is_some(),
        claimed: link.is_some() && mine.is_none() && !canceled,
        id: s.id,
        image: s.image,
    }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PayRefusal {
    pub status: u16,
    pub code: &'static str,
    /// Why the listing cannot be advertised: only with `target_refused`.
    pub reason: Option<&'static str>,
}

type PayResult = Result<BankOrderView, PayRefusal>;

const fn pay_refused(status: u16, code: &'static str) -> PayResult {
    Err(PayRefusal {
        status,
        code,
        reason: None,
    })
}

/// The shop presses Pay: one bank order for one session. ⛔ Claim first, then create: a double press must never make a second order with a
/// code of its own.
///
/// `shown_listing` and `shown_period` are what the page showed: an update that landed since must not turn a small button into a large order.
///
/// # Errors
/// What failed. An order that was made is then adopted by the next press.
pub async fn pay_checkout(
    cx: &Cx,
    id: &str,
    seller_id: Option<&str>,
    profile_id: Uuid,
    shown_listing: &str,
    shown_period: BankPeriod,
    now: DbTime,
) -> Result<PayResult, AdError> {
    let press = Press {
        cx: cx.clone(),
        id: id.to_owned(),
        seller_id: seller_id.unwrap_or_default().to_owned(),
        profile_id,
        token: random::<9>(),
        now,
    };
    let shown = (shown_listing.to_owned(), shown_period);
    let work = async move { press.pay(&shown.0, shown.1).await };
    cx.db.run_to_end(work).await
}

/// One press of Pay.
struct Press {
    cx: Cx,
    id: String,
    seller_id: String,
    profile_id: Uuid,
    /// Tells its claim from another press's.
    token: String,
    now: DbTime,
}

impl Press {
    async fn pay(
        &self,
        shown_listing: &str,
        shown_period: BankPeriod,
    ) -> Result<PayResult, AdError> {
        let (db, id) = (&self.cx.db, self.id.as_str());
        if load_any(db, id).await?.is_none() {
            return Ok(pay_refused(404, "not_found"));
        }
        if self.seller_id.is_empty() {
            return Ok(pay_refused(403, "no_shop"));
        }
        let claim = Link::Pending {
            pending: true,
            seller_id: self.seller_id.clone(),
            at: self.now.to_string(),
            token: self.token.clone(),
        };
        let key = link_key(id);
        let ttl = Some(CLAIM_TTL);
        if db.kv().set_if_absent(&key, &claim, ttl).await? {
            // Again under the claim: an update that landed before it is the line that this order is for.
            let Some(s) = load_any(db, id).await? else {
                self.release().await?;
                return Ok(pay_refused(404, "not_found"));
            };
            if shown_listing != s.listing_id || shown_period != s.period {
                self.release().await?;
                return Ok(pay_refused(409, "changed"));
            }
            return self.create_under_claim(&s).await;
        }
        Ok(match load_link(db, id).await? {
            Some(Link::Canceled { .. }) => pay_refused(409, "canceled"),
            Some(Link::Order(order)) if order.seller_id == self.seller_id => {
                // An order that this shop can no longer read is not "busy" for as long as the link lives.
                self.own_order(&order.order_id)
                    .await?
                    .map_or(pay_refused(409, "order_unavailable"), Ok)
            }
            Some(Link::Pending { seller_id, .. }) if seller_id == self.seller_id => {
                pay_refused(409, "busy")
            }
            _ => pay_refused(409, "taken"),
        })
    }

    async fn own_order(&self, order_id: &str) -> Result<Option<BankOrderView>, DbError> {
        get_bank_order(&self.cx, order_id, &self.seller_id, self.now).await
    }

    /// ⛔ Never a second order for one checkout, even after a crash: a press may have made its order and died before linking it. The awaiting
    /// order that this checkout made is then adopted, and never another checkout's or one from the dashboard.
    async fn create_under_claim(&self, s: &Session) -> Result<PayResult, AdError> {
        let kv = self.cx.db.kv();
        let made = orders_made_by(&self.cx.db, s, Some(&self.seller_id)).await?;
        let mut made = made.iter();
        let awaits = |ad: &&AdRow| order_status(ad, self.now) == BankOrderStatus::AwaitingTransfer;
        if let Some(ad) = made.find(awaits)
            && let Some(order) = self.own_order(&ad.id).await?
        {
            return self.link_order(s, order).await;
        }
        // Before the order is made: should this press die between the two, the session is there for as long as the order can be paid.
        let long = Some(seconds(LINKED_TTL_SEC));
        kv.set(&session_key(&self.id), &stretched(s, self.now), long)
            .await?;
        let order = NewOrder {
            seller_id: Some(self.seller_id.clone()),
            profile_id: self.profile_id,
            kind: Some("listing".to_owned()),
            listing_id: Some(s.listing_id.clone()),
            creative_id: None,
            period: Some(s.period.as_str().to_owned()),
            ucp_checkout: Some(s.id.clone()),
            now: self.now,
        };
        match create_bank_order(&self.cx, order).await {
            Ok(Ok(order)) => self.link_order(s, order).await,
            Ok(Err(refusal)) => {
                // The quote keeps its own life, not the stretched one.
                self.restore(s).await?;
                self.release().await?;
                Ok(Err(PayRefusal {
                    status: refusal.status,
                    code: code_of(refusal.code),
                    reason: refusal.reason,
                }))
            }
            Err(error) => {
                if let Err(error) = self.restore(s).await {
                    log(&error, "ucp.checkout.restore");
                }
                if let Err(error) = self.release().await {
                    log(&error, "ucp.checkout.release");
                }
                Err(error)
            }
        }
    }

    /// The session as it was before this press stretched it.
    async fn restore(&self, s: &Session) -> Result<(), AdError> {
        let ttl = Some(remaining(s, self.now)?);
        let kv = self.cx.db.kv();
        Ok(kv.set(&session_key(&self.id), s, ttl).await?)
    }

    /// Frees the slot only while it holds this press's own claim: never a Cancel's mark, nor a later press's.
    async fn release(&self) -> Result<(), DbError> {
        let db = &self.cx.db;
        match load_link(db, &self.id).await? {
            Some(Link::Pending { token, .. }) if token == self.token => {
                db.kv().delete(&link_key(&self.id)).await
            }
            _ => Ok(()),
        }
    }

    /// The link first: it is the durable record. When that write fails, the next press adopts the order; the session's own is covered by it.
    async fn link_order(&self, s: &Session, order: BankOrderView) -> Result<PayResult, AdError> {
        let kv = self.cx.db.kv();
        let long = Some(seconds(LINKED_TTL_SEC));
        let session = stretched(s, self.now);
        let link = Link::Order(Box::new(LinkedOrder {
            order_id: order.order.id.clone(),
            seller_id: self.seller_id.clone(),
            listing_id: s.listing_id.clone(),
            period: s.period,
            title: s.title.clone(),
            session: session.clone(),
        }));
        kv.set(&link_key(&self.id), &link, long).await?;
        if let Err(error) = kv.set(&session_key(&self.id), &session, long).await {
            log(&error, "ucp.checkout.stretch");
        }
        Ok(Ok(order))
    }
}

const fn code_of(code: OrderRefusalCode) -> &'static str {
    match code {
        OrderRefusalCode::BankUnavailable => "bank_unavailable",
        OrderRefusalCode::NoShop => "no_shop",
        OrderRefusalCode::BadRequest => "bad_request",
        OrderRefusalCode::CreativeAdsNotOpen => "creative_ads_not_open",
        OrderRefusalCode::TargetRefused => "target_refused",
        OrderRefusalCode::RateLimited => "rate_limited",
    }
}

fn log(error: &impl std::fmt::Display, op: &str) {
    let info = ErrorInfo {
        name: Some("Error".to_owned()),
        message: error.to_string(),
        stack: None,
    };
    log_error(info, Map::from_iter([("op".to_owned(), op.into())]));
}

#[cfg(test)]
#[path = "ucp_checkout_tests.rs"]
mod tests;
