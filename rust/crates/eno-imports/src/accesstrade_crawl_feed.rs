//! `src/lib/accesstrade-crawl-feed.ts`; unit `shared:lib#1`, note `shared-lib-1.md`.
//!
//! A crawl campaign's read in the shape the nightly job reconciles. The tracking link is built, not minted.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use eno_core::cx::Cx;
use eno_listings::partner_fetch::DELAY_MS;
use indexmap::{IndexMap, IndexSet};
use js_compat::url::encode_component;
use serde::Deserialize;
use serde::Serialize;
use serde_json::{Value, json};
use url::Url;

use crate::accesstrade_crawl::{
    CrawlOpts, CrawlRead, FetchTransport, PageTransport, Sleeper, TokioSleeper, read_hoang_ha_used,
    read_shop_dunk_used,
};

/// Public: it is in every link served.
pub const ACCESSTRADE_PUBLISHER_ID: &str = "7053736680188167797";
/// A read is trusted for its sold-out ids only with at least this many products in stock…
pub const SOLD_OUT_MIN_IN_STOCK: usize = 5;
/// …and at most this share of what it read sold out.
pub const SOLD_OUT_MAX_SHARE: f64 = 0.98;
/// The deadline of a read whose caller names none.
const DEFAULT_BUDGET_MS: i64 = 20 * 60_000;

/// What makes a read throw. The texts are those of TypeScript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CrawlError {
    NoReader(String),
    /// `String.fromCodePoint` on an entity beyond Unicode.
    CodePoint,
}

impl fmt::Display for CrawlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoReader(campaign) => write!(f, "no crawl reader for campaign {campaign}"),
            Self::CodePoint => {
                f.write_str("Arguments contain a value that is out of range of code points")
            }
        }
    }
}

impl std::error::Error for CrawlError {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedPrice {
    /// A whole number above zero.
    pub price: f64,
    pub affiliate_url: Option<String>,
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unpriced {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrawlFeed {
    pub prices: IndexMap<String, FeedPrice>,
    pub unpriced: IndexMap<String, Unpriced>,
    pub seen_ids: IndexSet<String>,
    pub seen: usize,
    pub complete: bool,
    pub dropped: usize,
    /// Ids whose title now declares new goods.
    pub new_skus: IndexSet<String>,
    /// Ids the shop itself shows as sold out; empty unless the read is trusted for it.
    pub sold_out_skus: IndexSet<String>,
    pub sold_out_distrusted: usize,
    /// What the reader reported, for the night's result line.
    pub read: Value,
}

/// The texts are those TypeScript throws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkError {
    NotACampaign(String),
    InvalidUrl,
    NotHttps(String),
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotACampaign(id) => write!(f, "trackingLink: not a campaign id: {id}"),
            Self::InvalidUrl => f.write_str("Invalid URL"),
            Self::NotHttps(url) => write!(f, "trackingLink: not an https product url: {url}"),
        }
    }
}

impl std::error::Error for LinkError {}

/// The AccessTrade tracking link for one product page of one campaign. https product pages only.
///
/// # Errors
/// A campaign id that is not 10 to 25 digits, a text that is no URL, or one that is not https.
pub fn tracking_link(campaign_id: &str, product_url: &str) -> Result<String, LinkError> {
    if !(10..=25).contains(&campaign_id.len()) || !campaign_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(LinkError::NotACampaign(campaign_id.to_owned()));
    }
    let url = Url::parse(product_url).map_err(|_| LinkError::InvalidUrl)?;
    if url.scheme() != "https" {
        return Err(LinkError::NotHttps(product_url.to_owned()));
    }
    Ok(format!(
        "https://go.isclix.com/deep_link/{ACCESSTRADE_PUBLISHER_ID}/{campaign_id}?url={}",
        encode_component(url.as_str())
    ))
}

#[derive(Clone, Copy)]
enum Reader {
    HoangHa,
    ShopDunk,
}

fn reader(campaign: &str) -> Option<Reader> {
    match campaign {
        "hoanghamobile" => Some(Reader::HoangHa),
        "shopdunk_web" => Some(Reader::ShopDunk),
        _ => None,
    }
}

#[must_use]
pub fn has_crawl_reader(campaign: &str) -> bool {
    reader(campaign).is_some()
}

/// "Sold out" from a broken page must not empty the shelf. A shelf checked against the shop's totals needs one product in stock.
#[must_use]
pub fn sold_out_trusted(r: &CrawlRead) -> bool {
    let out = r.rows.values().filter(|row| !row.in_stock).count();
    if r.shelf_proven == Some(true) {
        return r.complete && r.rows.len() > out;
    }
    #[allow(clippy::cast_precision_loss)]
    let share = out as f64 <= r.rows.len() as f64 * SOLD_OUT_MAX_SHARE;
    r.complete && r.rows.len() - out >= SOLD_OUT_MIN_IN_STOCK && share
}

#[must_use]
pub fn crawl_to_feed(r: &CrawlRead, campaign_id: &str) -> CrawlFeed {
    let mut prices = IndexMap::new();
    let mut unpriced = IndexMap::new();
    let mut seen_ids = r.unknown.clone();
    let mut sold_out_skus = IndexSet::new();
    let trusted = sold_out_trusted(r);
    let mut sold_out_distrusted = 0;
    let mut dropped = 0;
    for (sku, row) in &r.rows {
        // Seen sold out: the sold-out pass when the read is trusted for it, else unknown.
        if !row.in_stock {
            if trusted {
                sold_out_skus.insert(sku.clone());
            } else {
                seen_ids.insert(sku.clone());
                sold_out_distrusted += 1;
            }
            continue;
        }
        let whole = row.price.is_finite() && row.price.fract() == 0.0 && row.price > 0.0;
        match tracking_link(campaign_id, &row.url) {
            Ok(link) if whole => {
                let price = FeedPrice {
                    price: row.price,
                    affiliate_url: Some(link),
                    name: row.name.clone(),
                    url: row.url.clone(),
                };
                prices.insert(sku.clone(), price);
            }
            _ => {
                let entry = Unpriced {
                    name: row.name.clone(),
                    url: row.url.clone(),
                };
                unpriced.insert(sku.clone(), entry);
                dropped += 1;
            }
        }
        seen_ids.insert(sku.clone());
    }
    let mut read = json!({
        "rows": r.rows.len(),
        "unknown": r.unknown.len(),
        "skippedNew": r.skipped_new,
        "pages": r.log.pages,
        "failed": r.log.failed,
        "fatal": r.log.fatal,
    });
    if let (Some(reason), Some(map)) = (&r.log.reason, read.as_object_mut()) {
        map.insert("reason".to_owned(), Value::String(reason.clone()));
    }
    CrawlFeed {
        prices,
        unpriced,
        seen_ids,
        seen: r.rows.len() + r.unknown.len(),
        complete: r.complete,
        dropped,
        new_skus: r.new_skus.clone(),
        sold_out_skus,
        sold_out_distrusted,
        read,
    }
}

/// Reads one crawl campaign before the deadline and maps it; no photos. `held`: the ids we show as available now.
///
/// # Errors
/// A campaign without a reader, or what makes the read throw.
pub async fn fetch_crawl_prices(
    cx: &Cx,
    campaign: &str,
    campaign_id: &str,
    deadline_ms: Option<i64>,
    held: &[String],
) -> Result<CrawlFeed, CrawlError> {
    let transport = FetchTransport(&cx.fetch);
    fetch_with(
        &transport,
        &TokioSleeper,
        campaign,
        campaign_id,
        deadline_ms,
        held,
    )
    .await
}

async fn fetch_with(
    transport: &dyn PageTransport,
    sleeper: &dyn Sleeper,
    campaign: &str,
    campaign_id: &str,
    deadline_ms: Option<i64>,
    held: &[String],
) -> Result<CrawlFeed, CrawlError> {
    let reader = reader(campaign).ok_or_else(|| CrawlError::NoReader(campaign.to_owned()))?;
    let opts = CrawlOpts {
        deadline_ms: deadline_ms.unwrap_or_else(|| sleeper.now_ms() + DEFAULT_BUDGET_MS),
        with_photos: false,
        held,
        transport,
        delay_ms: DELAY_MS.unsigned_abs(),
        sleeper,
    };
    let read = match reader {
        Reader::HoangHa => read_hoang_ha_used(&opts).await?,
        Reader::ShopDunk => read_shop_dunk_used(&opts).await?,
    };
    Ok(crawl_to_feed(&read, campaign_id))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::accesstrade_crawl::{CrawlLog, CrawlRow, tests::cases};

    fn read_of(v: &Value) -> CrawlRead {
        let rows = v["rows"].as_array().unwrap().iter().map(|r| {
            let sku = r["sku"].as_str().unwrap().to_owned();
            let row = CrawlRow {
                sku: sku.clone(),
                name: r["name"].as_str().unwrap().to_owned(),
                price: r["price"].as_f64().unwrap(),
                url: r["url"].as_str().unwrap().to_owned(),
                in_stock: r["inStock"].as_bool().unwrap(),
                images: Vec::new(),
                desc: String::new(),
            };
            (sku, row)
        });
        let set = |key: &str| -> IndexSet<String> {
            v[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_owned())
                .collect()
        };
        CrawlRead {
            rows: rows.collect(),
            unknown: set("unknown"),
            skipped_new: usize::try_from(v["skippedNew"].as_u64().unwrap()).unwrap(),
            new_skus: set("newSkus"),
            complete: v["complete"].as_bool().unwrap(),
            shelf_proven: v["shelfProven"].as_bool(),
            log: CrawlLog {
                pages: u32::try_from(v["log"]["pages"].as_u64().unwrap()).unwrap(),
                failed: u32::try_from(v["log"]["failed"].as_u64().unwrap()).unwrap(),
                fatal: v["log"]["fatal"].as_bool().unwrap(),
                reason: v["log"]["reason"].as_str().map(str::to_owned),
            },
        }
    }

    /// The feed as the TypeScript recording writes it.
    fn shape(f: &CrawlFeed) -> Value {
        let prices: Vec<Value> = f
            .prices
            .iter()
            .map(|(k, p)| json!([k, p.price, p.affiliate_url, p.name, p.url]))
            .collect();
        let unpriced: Vec<Value> = f
            .unpriced
            .iter()
            .map(|(k, p)| json!([k, p.name, p.url]))
            .collect();
        json!({
            "prices": prices, "unpriced": unpriced, "seenIds": f.seen_ids, "seen": f.seen, "complete": f.complete,
            "dropped": f.dropped, "newSkus": f.new_skus, "soldOutSkus": f.sold_out_skus,
            "soldOutDistrusted": f.sold_out_distrusted, "read": f.read,
        })
    }

    /// Numbers of the recording and of the port compared as JavaScript prints them.
    fn js(v: &Value) -> String {
        js_compat::json::stringify(v).unwrap()
    }

    #[test]
    fn a_link_is_built_as_typescript_builds_it() {
        for case in cases("link", "link") {
            let [id, url] = [&case["in"][0], &case["in"][1]].map(|v| v.as_str().unwrap());
            let got = match tracking_link(id, url) {
                Ok(link) => json!({ "ok": link }),
                Err(e) => json!({ "err": e.to_string() }),
            };
            assert_eq!(got, case["out"], "{id} {url:?}");
        }
    }

    #[test]
    fn a_read_maps_as_typescript_maps_it() {
        for case in cases("feed", "feed") {
            let read = read_of(&case["in"]);
            let campaign = case["campaign"].as_str().unwrap();
            assert_eq!(
                Value::Bool(sold_out_trusted(&read)),
                case["trusted"],
                "{}",
                case["in"]
            );
            let got = shape(&crawl_to_feed(&read, campaign));
            assert_eq!(js(&got), js(&case["out"]), "{}", case["in"]);
        }
    }

    #[test]
    fn two_campaigns_have_a_reader() {
        for campaign in ["hoanghamobile", "shopdunk_web"] {
            assert!(has_crawl_reader(campaign));
        }
        for campaign in ["", "constructor", "Hoanghamobile", "cellphones_cps"] {
            assert!(!has_crawl_reader(campaign));
        }
    }

    #[tokio::test]
    async fn a_campaign_is_read_and_mapped() {
        use crate::accesstrade_crawl::tests::{Fake, scenarios};
        for case in scenarios("price") {
            let fake = Fake::of(&case);
            let held = fake.held.clone();
            let campaign = case["campaign"].as_str().unwrap();
            let got = fetch_with(
                &fake,
                &fake,
                campaign,
                "6800497735607325103",
                case["deadline"].as_i64(),
                &held,
            )
            .await;
            let got = match got {
                Ok(feed) => shape(&feed),
                Err(e) => json!({ "throws": e.to_string() }),
            };
            assert_eq!(js(&got), js(&case["out"]), "{}", case["name"]);
            assert_eq!(fake.log(), case["calls"], "{}", case["name"]);
        }
    }

    #[test]
    fn a_read_can_run_in_a_request() {
        fn send<T: Send>(_: &T) {}
        fn check(cx: &Cx) {
            send(&fetch_crawl_prices(cx, "", "", None, &[]));
        }
        let _ = check;
    }
}
