//! `src/lib/listing-guard.ts`; unit `shared:lib#26`, note `shared-lib-26.md`.
//!
//! Every new post and every edit of its words, price or intent passes here (owner, 2026-11-22). First what costs nothing: a real price where
//! one is asked, and no home for rent among the goods. Then one question to Jev, on the words alone: is this an advert, is the price made up?
//!
//! ⛔ The model is pinned and the wording is the measured one: the limits belong to them.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::listing_guard_copy::ListingGuardCode;
use crate::listing_photo_refusal::photo_check_exempt_for;
use eno_base::home_rental_title::home_filed_as_goods;
use eno_base::log::{ErrorInfo, log_error, log_info};
use eno_base::publish_guard::PublishBlocked;
use eno_base::vnd::{MoneyLocale, format_money_full};
use eno_core::cx::{Config, Cx};
use eno_db::{Db, DbError, DbTime};
use eno_fetch::{Bounds, Call, Failure, Fetch, Redirects};
use futures_util::future::join_all;
use js_compat::date::to_iso_string;
use js_compat::text::{is_space, trim, utf16_truncate};
use js_compat::value::to_number;
use serde::Deserialize;
use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

pub const MIN_PRICE_VND: f64 = 1_000.0;
const PRICED_INTENTS: [&str; 5] = ["sell", "rent", "wholesale", "service", "event"];

pub const JEV_MODEL: &str = "jev-1.14.0";
/// From here on it is an advert.
pub const JEV_PROMO: f64 = 0.7;
/// From here on the price is made up.
pub const JEV_FAKE_PRICE: f64 = 0.85;
const JEV_URL: &str = "https://api.typesafe.ai/v1/systemone";
const JEV_DEADLINE: Duration = Duration::from_millis(2_500);
/// Chosen: an answer has a few hundred bytes. TypeScript has no bound.
const MOST_BYTES: usize = 1 << 20;
/// Calls a UTC day for everyone.
pub const JEV_DAILY_CAP: i64 = 200_000;
/// Calls a UTC day for one shop: past it its posts are refused, so burning the calls opens no way round the check.
pub const JEV_SELLER_DAILY_CAP: i64 = 500;
const COUNTED_FOR: Duration = Duration::from_secs(2 * 86_400);
const DESCRIPTION_CHARS: usize = 500;
const BULK_BUDGET: Duration = Duration::from_secs(20);
/// TypeScript asks eight at a time; here four, as everywhere (decision 5).
const AT_ONCE: usize = 4;

const PROMO_QUESTION: &str = "This marketplace post advertises a business, venue, event, show, menu, brand or deal instead of offering one specific item, property, vehicle, job, lesson or service for sale, rent or hire.";
const FAKE_PRICE_QUESTION: &str = "The stated price is a placeholder or token amount (such as 1 đ, 0 or 1,000 đ for something clearly worth far more) rather than the real asking price. A genuine free giveaway, a salary, or a job with no price is NOT a placeholder.";
/// A notice about an event or a club is just what belongs here.
const NO_PROMO_QUESTION_IN: &str = "community-events";

/// A row of a bulk upload: [`GuardListing`] without its shop.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardRow {
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subcategory: Option<String>,
    pub listing_type: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub price: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub district: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home_filed_before: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardListing {
    pub seller_id: String,
    pub category: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subcategory: Option<String>,
    pub listing_type: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub price: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub district: Option<String>,
    /// An edit of a listing that already was a home for rent among the goods: that rule stands aside.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home_filed_before: Option<bool>,
}

/// What the checks read of either.
#[derive(Clone, Copy, Debug)]
struct Post<'a> {
    seller: &'a str,
    category: &'a str,
    subcategory: Option<&'a str>,
    listing_type: &'a str,
    title: &'a str,
    description: &'a str,
    price: f64,
    district: &'a str,
    home_filed_before: bool,
}

impl<'a> Post<'a> {
    fn of(l: &'a GuardListing) -> Self {
        Self {
            seller: &l.seller_id,
            category: &l.category,
            subcategory: l.subcategory.as_deref(),
            listing_type: &l.listing_type,
            title: &l.title,
            description: l.description.as_deref().unwrap_or_default(),
            price: l.price,
            district: l.district.as_deref().unwrap_or_default(),
            home_filed_before: l.home_filed_before.unwrap_or(false),
        }
    }

    fn of_row(seller: &'a str, l: &'a GuardRow) -> Self {
        Self {
            seller,
            category: &l.category,
            subcategory: l.subcategory.as_deref(),
            listing_type: &l.listing_type,
            title: &l.title,
            description: l.description.as_deref().unwrap_or_default(),
            price: l.price,
            district: l.district.as_deref().unwrap_or_default(),
            home_filed_before: l.home_filed_before.unwrap_or(false),
        }
    }

    /// What needs no model.
    fn free_problem(&self) -> Option<ListingGuardCode> {
        if !self.home_filed_before
            && home_filed_as_goods(self.category, self.listing_type, self.title, None)
        {
            return Some(ListingGuardCode::HomeRentalCategory);
        }
        price_floor_problem(self.listing_type, self.price)
    }
}

#[must_use]
pub fn is_priced_intent(listing_type: &str) -> bool {
    PRICED_INTENTS.contains(&listing_type)
}

/// A priced intent without a real price. NaN is none.
#[must_use]
pub fn price_floor_problem(listing_type: &str, price: f64) -> Option<ListingGuardCode> {
    let real = price >= MIN_PRICE_VND;
    (is_priced_intent(listing_type) && !real).then_some(ListingGuardCode::PriceRequired)
}

type Money = fn(f64, &str, MoneyLocale) -> String;

/// The service that is asked.
struct Jev {
    fetch: Fetch,
    /// None: not configured, and then nothing is asked.
    key: Option<String>,
    url: String,
    limit: Duration,
    money: Money,
}

impl Jev {
    fn new(config: &Config, fetch: Fetch) -> Self {
        let key = config.get("TYPESAFE_API_KEY").map(trim);
        Self {
            fetch,
            key: key.filter(|key| !key.is_empty()).map(str::to_owned),
            url: JEV_URL.to_owned(),
            limit: JEV_DEADLINE,
            money: format_money_full,
        }
    }

    /// The post as a buyer reads it, its description cut.
    fn state(&self, l: &Post<'_>) -> String {
        let price = if l.price > 0.0 {
            (self.money)(l.price, "₫", MoneyLocale::En)
        } else {
            "none".to_owned()
        };
        let words = l
            .description
            .split(is_space)
            .filter(|word| !word.is_empty());
        let description = words.collect::<Vec<_>>().join(" ");
        let district = if l.district.is_empty() {
            "—"
        } else {
            l.district
        };
        format!(
            "Category: {}\nListing type: {}\nTitle: {}\nPrice: {price}\nArea: {district}\nDescription: {}",
            l.category,
            l.listing_type,
            l.title,
            utf16_truncate(&description, DESCRIPTION_CHARS)
        )
    }

    async fn ask(&self, key: &str, l: &Post<'_>) -> Result<JevVerdict, Trouble> {
        let ask_promo = l.category != NO_PROMO_QUESTION_IN;
        let priced = is_priced_intent(l.listing_type);
        let mut questions = Map::new();
        let mut add = |name: &str, words: &str| {
            let question = json!({ "type": "noul", "instructions": words });
            questions.insert(name.to_owned(), question);
        };
        if ask_promo {
            add("promo", PROMO_QUESTION);
        }
        if priced {
            add("fake_price", FAKE_PRICE_QUESTION);
        }
        let body = json!({ "model": JEV_MODEL, "state": self.state(l), "questions": questions });
        // The words go to this address and no other.
        let call = Call::post(self.url.as_str())
            .bearer(key)
            .json(&body)
            .redirects(Redirects::Fail);
        let bounds = Bounds::new(self.limit, MOST_BYTES);
        let reply = self.fetch.send(call, bounds).await?;
        if !reply.ok() {
            return Err(Trouble::Status(reply.status()));
        }
        let answer = reply.json().await?;
        if answer.is_null() {
            return Err(Trouble::Failed("the answer is null".to_owned()));
        }
        let read = |name: &str| {
            let p = answer.pointer(&format!("/answers/{name}/noul"))?.as_f64();
            p.filter(|p| (0.0..=1.0).contains(p))
        };
        let promo = if ask_promo {
            read("promo").ok_or(Trouble::Shape)?
        } else {
            0.0
        };
        let fake_price = if priced {
            Some(read("fake_price").ok_or(Trouble::Shape)?)
        } else {
            None
        };
        let tokens = to_number(answer.pointer("/usage/input_tokens"));
        Ok(JevVerdict {
            promo,
            fake_price,
            tokens: if tokens.is_nan() { 0.0 } else { tokens },
        })
    }

    async fn verdict(&self, db: &Db, l: &Post<'_>) -> Checked {
        let Some(key) = self.key.as_deref() else {
            return Checked::Not;
        };
        if !is_priced_intent(l.listing_type) && l.category == NO_PROMO_QUESTION_IN {
            return Checked::Not;
        }
        match charge(db, l.seller).await {
            Charge::Ok => {}
            Charge::SellerCap => return Checked::SellerCap,
            Charge::Off => return Checked::Not,
        }
        match self.ask(key, l).await {
            Ok(verdict) => Checked::Read(verdict),
            Err(trouble) => {
                trouble.log();
                Checked::Not
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct JevVerdict {
    promo: f64,
    /// None: not asked.
    fake_price: Option<f64>,
    tokens: f64,
}

impl JevVerdict {
    fn problem(&self) -> Option<ListingGuardCode> {
        if self.promo >= JEV_PROMO {
            Some(ListingGuardCode::NotAListing)
        } else if self.fake_price.is_some_and(|p| p >= JEV_FAKE_PRICE) {
            Some(ListingGuardCode::PricePlaceholder)
        } else {
            None
        }
    }

    fn log(&self, l: &Post<'_>, bulk: bool) {
        let mut line = fields([
            ("promo", self.promo.into()),
            ("fakePrice", self.fake_price.into()),
            ("tokens", self.tokens.into()),
            (
                "refused",
                self.problem().map(ListingGuardCode::as_str).into(),
            ),
            ("category", l.category.into()),
            ("listingType", l.listing_type.into()),
        ]);
        if bulk {
            line.insert("bulk".to_owned(), true.into());
        }
        log_info("listing_guard_jev", line);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Checked {
    Read(JevVerdict),
    /// No key, the cap for everyone, or no answer that can be used: the post goes on.
    Not,
    /// The shop is past its own cap: refused.
    SellerCap,
}

fn fields<const N: usize>(pairs: [(&str, Value); N]) -> Map<String, Value> {
    pairs
        .map(|(name, value)| (name.to_owned(), value))
        .into_iter()
        .collect()
}

/// Why there is no answer.
#[derive(Debug, PartialEq, Eq)]
enum Trouble {
    Status(u16),
    Shape,
    Timeout,
    Failed(String),
}

impl Trouble {
    fn log(self) {
        match self {
            Self::Status(status) => {
                log_info(
                    "listing_guard_jev_http",
                    fields([("status", status.into())]),
                );
            }
            Self::Shape => log_info("listing_guard_jev_shape", Map::new()),
            Self::Timeout => {
                let ms = u64::try_from(JEV_DEADLINE.as_millis()).unwrap_or(u64::MAX);
                log_info("listing_guard_jev_timeout", fields([("ms", ms.into())]));
            }
            Self::Failed(message) => log_failure(message, "listing_guard_jev"),
        }
    }
}

impl From<Failure> for Trouble {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Timeout => Self::Timeout,
            other => Self::Failed(other.to_string()),
        }
    }
}

fn log_failure(message: String, op: &str) {
    let error = ErrorInfo {
        name: Some("Error".to_owned()),
        message,
        stack: None,
    };
    log_error(error, fields([("op", op.into())]));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Charge {
    Ok,
    SellerCap,
    /// No call: the cap for everyone, or the counter is down.
    Off,
}

/// One call, charged to the shop and then to everyone. A refused charge is given back.
async fn charge(db: &Db, seller: &str) -> Charge {
    let now = DbTime::now().millis() as f64;
    let day = to_iso_string(now).unwrap_or_default();
    let day = day.get(..10).unwrap_or_default();
    let own = format!("listing-guard-jev-seller:{seller}:{day}");
    let all = format!("listing-guard-jev:{day}");
    let mut charged = false;
    // An error: the counter is down, so no call.
    if let Ok(charge @ (Charge::Ok | Charge::SellerCap)) =
        try_charge(db, seller, &own, &all, &mut charged).await
    {
        return charge;
    }
    if charged && let Err(error) = db.kv().incr_by(&own, -1, Some(COUNTED_FOR)).await {
        log_failure(error.to_string(), "listing_guard.refund");
    }
    Charge::Off
}

/// `charged`: whether the shop still carries the charge, also when this fails.
async fn try_charge(
    db: &Db,
    seller: &str,
    own: &str,
    all: &str,
    charged: &mut bool,
) -> Result<Charge, DbError> {
    let kv = db.kv();
    let ttl = Some(COUNTED_FOR);
    let mine = kv.incr_by(own, 1, ttl).await?;
    *charged = true;
    if mine > JEV_SELLER_DAILY_CAP {
        kv.incr_by(own, -1, ttl).await?;
        *charged = false;
        log_info(
            "listing_guard_jev_seller_cap",
            fields([
                ("sellerId", seller.into()),
                ("cap", JEV_SELLER_DAILY_CAP.into()),
            ]),
        );
        return Ok(Charge::SellerCap);
    }
    if kv.incr_by(all, 1, ttl).await? <= JEV_DAILY_CAP {
        return Ok(Charge::Ok);
    }
    kv.incr_by(all, -1, ttl).await?;
    log_info(
        "listing_guard_jev_cap",
        fields([("cap", JEV_DAILY_CAP.into())]),
    );
    Ok(Charge::Off)
}

/// The refusal has one of the [`ListingGuardCode`]s.
///
/// # Errors
/// The refusal.
pub async fn assert_listing_guard(ctx: &Cx, l: &GuardListing) -> Result<(), PublishBlocked> {
    assert_with(ctx, &Jev::new(&ctx.config, ctx.fetch.clone()), l).await
}

async fn assert_with(ctx: &Cx, jev: &Jev, l: &GuardListing) -> Result<(), PublishBlocked> {
    let post = Post::of(l);
    if photo_check_exempt_for(ctx, post.category, post.subcategory, post.seller).await {
        return Ok(());
    }
    let refuse = |code: ListingGuardCode| Err(PublishBlocked::from(code.block_code()));
    if let Some(code) = post.free_problem() {
        return refuse(code);
    }
    match jev.verdict(&ctx.db, &post).await {
        Checked::SellerCap => refuse(ListingGuardCode::ListingCheckLimit),
        Checked::Not => Ok(()),
        Checked::Read(verdict) => {
            verdict.log(&post, false);
            verdict.problem().map_or(Ok(()), refuse)
        }
    }
}

/// Many rows of one shop, up to 200: the refusal of each, or none. A `None` row is one the caller refuses anyway.
///
/// After 20 seconds no new question is asked: the caller still has the photos to do.
pub async fn listing_guard_problems(
    ctx: &Cx,
    seller: &str,
    rows: &[Option<GuardRow>],
) -> Vec<Option<ListingGuardCode>> {
    let jev = Jev::new(&ctx.config, ctx.fetch.clone());
    problems_with(ctx, &jev, seller, rows, BULK_BUDGET).await
}

async fn problems_with(
    ctx: &Cx,
    jev: &Jev,
    seller: &str,
    rows: &[Option<GuardRow>],
    budget: Duration,
) -> Vec<Option<ListingGuardCode>> {
    let mut out = vec![None; rows.len()];
    let mut pending = Vec::new();
    // Asked once for each shelf.
    let mut exempt: HashMap<(&str, &str), bool> = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        let Some(row) = row else { continue };
        let post = Post::of_row(seller, row);
        let shelf = (post.category, post.subcategory.unwrap_or_default());
        let exempt = match exempt.get(&shelf) {
            Some(known) => *known,
            None => {
                let answer =
                    photo_check_exempt_for(ctx, post.category, post.subcategory, seller).await;
                exempt.insert(shelf, answer);
                answer
            }
        };
        if exempt {
            continue;
        }
        match post.free_problem() {
            Some(code) => {
                if let Some(slot) = out.get_mut(i) {
                    *slot = Some(code);
                }
            }
            None => pending.push((i, post)),
        }
    }

    let until = Instant::now() + budget;
    let next = AtomicUsize::new(0);
    let worker = || async {
        let mut found = Vec::new();
        // One task runs all workers, and none waits between the look at the clock and its turn.
        while let Some((i, post)) = pending.get(next.load(Ordering::Relaxed)) {
            if Instant::now() > until {
                let unchecked = pending.len() - next.swap(pending.len(), Ordering::Relaxed);
                log_info(
                    "listing_guard_bulk_budget",
                    fields([("unchecked", unchecked.into())]),
                );
                break;
            }
            next.fetch_add(1, Ordering::Relaxed);
            match jev.verdict(&ctx.db, post).await {
                Checked::SellerCap => found.push((*i, ListingGuardCode::ListingCheckLimit)),
                Checked::Not => {}
                Checked::Read(verdict) => {
                    verdict.log(post, true);
                    found.extend(verdict.problem().map(|code| (*i, code)));
                }
            }
        }
        found
    };
    let workers = (0..AT_ONCE.min(pending.len())).map(|_| worker());
    for (i, code) in join_all(workers).await.into_iter().flatten() {
        if let Some(slot) = out.get_mut(i) {
            *slot = Some(code);
        }
    }
    out
}

#[cfg(test)]
#[path = "listing_guard_tests.rs"]
pub(crate) mod tests;
