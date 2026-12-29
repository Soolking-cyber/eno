//! `src/lib/ads/offer.ts`; unit `shared:lib/ads#4`, note `shared-lib_ads-4.md`.
//!
//! What an ad costs, where it is shown and what it may not say: as a plain answer ([`ad_offer`], for everybody) and as the payment request
//! of x402 ([`ad_payment_required`], for a buyer). The words come from `contract/ad-offer.json`.
//!
//! ⛔ The description of the request is listed in Coinbase's directory: it describes and never instructs, in at most 500 characters.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
    fmt,
    sync::{Mutex, PoisonError},
};

use eno_base::edition::EditionConfig;
use eno_core::{
    cx::{Config, Cx},
    edition_scope::EditionScope,
};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_listings::{
    facet_counts::{read_categories, read_groups},
    feed_query::{FeedError, FeedOptions, Feeds},
};
use eno_oauth::protected_resource::Site;
use js_compat::url::Query;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    bank_config::bank_config,
    creative_gate::creative_ads_open,
    review_jev::words,
    serve::log_failure,
    x402_config::{
        AD_WEEK_HOURS, NotAnInteger, X402Config, ad_price_atomic_for, ad_requirements, usdc_text,
    },
    x402_wire::{PaymentRequired, X402_VERSION},
};

/// The approved ad's id beside its payment request, whose body stays exactly that of x402.
pub const HEADER_CREATIVE_ID: &str = "Eno-Ad-Creative-Id";

const AUDIENCE_MS: i64 = 3_600_000;

#[derive(Debug)]
pub enum OfferError {
    /// A setting of the server that says nothing usable.
    Settings(String),
    /// `contract/ad-offer.json` cannot be read, which the tests would show.
    Words,
    Price(NotAnInteger),
    Feed(FeedError),
    Db(DbError),
}

impl fmt::Display for OfferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Settings(what) => f.write_str(what),
            Self::Words => f.write_str("the words of the offer are missing"),
            Self::Price(error) => error.fmt(f),
            Self::Feed(error) => error.fmt(f),
            Self::Db(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for OfferError {}

impl From<NotAnInteger> for OfferError {
    fn from(error: NotAnInteger) -> Self {
        Self::Price(error)
    }
}

impl From<FeedError> for OfferError {
    fn from(error: FeedError) -> Self {
        Self::Feed(error)
    }
}

impl From<DbError> for OfferError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

/// The site's own address, which every address of the offer begins with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferUrls {
    origin: String,
}

impl OfferUrls {
    /// For the start of the service: TypeScript does not start either when `NEXT_PUBLIC_APP_URL` is no address.
    ///
    /// # Errors
    /// [`OfferError::Settings`]
    pub fn from_config(config: &Config) -> Result<Self, OfferError> {
        let origin = Site::from_config(config).origin;
        if origin.is_empty() {
            let why = "NEXT_PUBLIC_APP_URL is not an address".to_owned();
            return Err(OfferError::Settings(why));
        }
        Ok(Self { origin })
    }

    /// `AD_POLICY_URL`
    #[must_use]
    pub fn policy_url(&self) -> String {
        format!("{}/advertising-policy", self.origin)
    }

    /// Puts the address where the words leave it open.
    fn fill(&self, words: &mut Value) {
        match words {
            Value::String(text) if text.contains("{SITE_ORIGIN}") => {
                *text = text.replace("{SITE_ORIGIN}", &self.origin);
            }
            Value::Array(parts) => parts.iter_mut().for_each(|part| self.fill(part)),
            Value::Object(parts) => parts.values_mut().for_each(|part| self.fill(part)),
            _ => {}
        }
    }

    fn filled(&self, text: &str) -> String {
        text.replace("{SITE_ORIGIN}", &self.origin)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OfferPrice {
    pub usdc: String,
    pub amount_atomic: String,
    pub asset: String,
    pub network: String,
    pub network_name: String,
    pub pay_to: String,
}

/// What so many hours cost. Every whole number of hours up to `max_hours` is sold, at its part of the week's price.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SamplePrice {
    pub hours: u32,
    pub label: String,
    pub usdc: String,
    pub amount_atomic: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HowToBuy {
    pub http: String,
    pub mcp: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryAudience {
    /// Its slug.
    pub category: String,
    pub listings: i64,
}

/// What an agent can weigh the offer by.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdAudience {
    pub public_listings: i64,
    /// The largest first.
    pub by_category: Vec<CategoryAudience>,
    pub running_ads: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AdOffer {
    /// `false`, without a price: ads are not on sale.
    pub available: bool,
    pub price: Option<OfferPrice>,
    pub prices: Vec<SamplePrice>,
    pub min_hours: f64,
    pub max_hours: f64,
    pub price_vnd_reference: f64,
    pub duration_days: f64,
    pub placements: Vec<Value>,
    pub label: String,
    pub requires: String,
    pub how_to_buy: HowToBuy,
    /// An advertiser's own ad. `status` is "testing" while only eno's admins can buy one, and `note` then says so.
    pub creative_ads: Value,
    /// For people, never for agents. ⛔ Never with the account number, which only the shop's own order shows.
    pub bank_transfer: Value,
    #[serde(default)]
    pub audience: AdAudience,
}

/// Where the payment request is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Http,
    Mcp,
}

/// What is paid for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdKind {
    Listing,
    /// An ad of the advertiser's own, already approved.
    Creative,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Banned,
    Claim,
    Permit,
}

/// The payment request for `hours`, which the caller has checked. An empty `error` is none.
///
/// Only the request for a listing carries the entry for the directory: that is bought in one call, an ad of one's own needs its review first.
#[must_use]
pub fn ad_payment_required(
    urls: &OfferUrls,
    cfg: &X402Config,
    t: Transport,
    error: Option<&str>,
    hours: u32,
    kind: AdKind,
) -> PaymentRequired {
    let (transport, example) = match t {
        Transport::Http => ("http", "body"),
        Transport::Mcp => ("mcp", "example"),
    };
    let mut asked = words().asked[transport].clone();
    urls.fill(&mut asked);
    // The example is as long as what is priced beside it.
    let input = asked.pointer_mut("/extensions/bazaar/info/input");
    if let Some(shown) = input.and_then(|input| input.pointer_mut(&format!("/{example}/hours"))) {
        *shown = hours.into();
    }
    let extensions = serde_json::from_value(asked["extensions"].take()).ok();
    PaymentRequired {
        x402_version: X402_VERSION,
        error: error.filter(|error| !error.is_empty()).map(str::to_owned),
        resource: serde_json::from_value(asked["resource"].take()).unwrap_or_default(),
        accepts: vec![ad_requirements(cfg, hours)],
        extensions: extensions.filter(|_| kind == AdKind::Listing),
    }
}

/// The offer as everybody may read it. `cfg` is `None` while nothing is for sale.
///
/// # Errors
/// The listings could not be counted, or a setting says nothing usable.
pub async fn ad_offer(
    cx: &Cx,
    cfg: Option<&X402Config>,
    now: DbTime,
) -> Result<AdOffer, OfferError> {
    let urls = OfferUrls::from_config(&cx.config)?;
    let mut offer = words().offer.clone().ok_or(OfferError::Words)?;
    offer.how_to_buy.http = urls.filled(&offer.how_to_buy.http);
    offer.how_to_buy.mcp = urls.filled(&offer.how_to_buy.mcp);
    urls.fill(&mut offer.creative_ads);
    urls.fill(&mut offer.bank_transfer);
    if creative_ads_open(&cx.config) {
        offer.creative_ads["status"] = "open".into();
        offer.creative_ads["note"] = Value::Null;
    }
    let bank = bank_config(&|name: &str| cx.config.get(name).map(str::to_owned));
    offer.bank_transfer["available"] = bank.is_some().into();
    if let Some(cfg) = cfg {
        let week = ad_requirements(cfg, AD_WEEK_HOURS);
        offer.available = true;
        offer.price = Some(OfferPrice {
            usdc: usdc_text(&week.amount)?,
            amount_atomic: week.amount,
            asset: week.asset,
            network: week.network,
            network_name: cfg.network_label.to_owned(),
            pay_to: week.pay_to,
        });
        let samples = [
            (1, "1 hour"),
            (24, "1 day"),
            (AD_WEEK_HOURS, "7 days"),
            (720, "30 days"),
        ];
        offer.prices = samples
            .into_iter()
            .map(|(hours, label)| {
                let amount_atomic = ad_price_atomic_for(cfg, hours);
                Ok(SamplePrice {
                    hours,
                    label: label.to_owned(),
                    usdc: usdc_text(&amount_atomic)?,
                    amount_atomic,
                })
            })
            .collect::<Result<_, NotAnInteger>>()?;
    }
    offer.audience = ad_audience(cx, now).await?;
    Ok(offer)
}

static AUDIENCE: Mutex<Option<(i64, AdAudience)>> = Mutex::new(None);

/// Counted once an hour for the whole process.
async fn ad_audience(cx: &Cx, now: DbTime) -> Result<AdAudience, OfferError> {
    let kept = || AUDIENCE.lock().unwrap_or_else(PoisonError::into_inner);
    let now_ms = now.millis();
    let fresh = |at: i64| now_ms - at < AUDIENCE_MS;
    if let Some((_, audience)) = kept().as_ref().filter(|(at, _)| fresh(*at)) {
        return Ok(audience.clone());
    }
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned));
    let edition = EditionScope::new(cx.db.clone(), &edition.map_err(OfferError::Settings)?);
    let feeds = Feeds::new(cx, edition);
    let everything = feeds
        .build_feed_filters(None, &Query::default(), &FeedOptions::at(now))
        .await?
        .all();
    let (groups, categories, running) = tokio::join!(
        read_groups(&cx.db, &["categoryId"], &[], |sql| everything
            .push_sql(sql, "")),
        read_categories(&cx.db),
        running_ads(&cx.db, now),
    );
    let slugs: HashMap<String, String> = categories?.into_iter().collect();
    // Already the largest first.
    let by_category = groups?.into_iter().filter_map(|group| {
        let id = group.keys.into_iter().next()??;
        Some(CategoryAudience {
            category: slugs.get(&id).cloned().unwrap_or(id),
            listings: group.n,
        })
    });
    let by_category: Vec<_> = by_category.collect();
    let audience = AdAudience {
        public_listings: by_category.iter().map(|c| c.listings).sum(),
        by_category,
        running_ads: running.unwrap_or_else(|error| {
            log_failure("ads.audience", &error);
            0
        }),
    };
    *kept() = Some((now_ms, audience.clone()));
    Ok(audience)
}

async fn running_ads(db: &Db, now: DbTime) -> Result<i64, DbError> {
    let count = sqlx::query_scalar(
        r#"SELECT count(*) FROM "ListingAd" WHERE status = 'active' AND "startsAt" <= $1 AND "endsAt" > $1"#,
    );
    Ok(count.bind(now).fetch_one(db).await?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The payment requests are compared in `review_jev_tests.rs`, the whole offer in `serve_tests.rs`.
    #[test]
    fn a_site_without_an_address_does_not_start() {
        let at = |url: &str| {
            let set = [("NEXT_PUBLIC_APP_URL".to_owned(), url.to_owned())];
            OfferUrls::from_config(&Config::new(set))
        };
        assert!(matches!(at("eno.vn"), Err(OfferError::Settings(_))));
        assert_eq!(
            at("").unwrap().policy_url(),
            "https://eno.vn/advertising-policy"
        );
    }
}
