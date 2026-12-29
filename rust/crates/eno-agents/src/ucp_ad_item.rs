//! `src/lib/ucp/ad-item.ts`; unit `shared:lib/ucp#1`, note `shared-lib_ucp-1.md`.
//!
//! eno.vn's own product in UCP: an ad on a listing (`ad:<listingId>`, one variant per period). A listing is advertisable
//! here only if the public may see it (the MCP detail read) and ads may run on it (`check_ad_listing` with its own shop).

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use eno_ads::bank_periods::BankPeriod;
use eno_ads::book::{AdError, check_ad_listing};
use eno_ads::serve::AdPick;
use eno_base::edition::EditionConfig;
use eno_base::listing_where::ListingWhere;
use eno_browse::listings_feed_payload::{FeedError, FeedPayloads, Feeds, Neighbours};
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_db::{BoxFuture, DbError, DbTime};
use eno_listings::semantic_rank::Engine;
use serde_json::{Map, Value, json};

use crate::mcp_search_tools::{SearchDeps, SearchError, Surface, get_listing_details};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Vi,
}

pub const AD_PREFIX: &str = "ad:";

/// `^ad:([A-Za-z0-9_-]{1,64})(?::(week|month|quarter))?$`
#[must_use]
pub fn parse_ad_id(id: &str) -> Option<(String, Option<BankPeriod>)> {
    let rest = id.strip_prefix(AD_PREFIX)?;
    let (listing, period) = match rest.split_once(':') {
        Some((listing, period)) => (listing, Some(BankPeriod::parse(period)?)),
        None => (rest, None),
    };
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    ((1..=64).contains(&listing.len()) && listing.bytes().all(word))
        .then(|| (listing.to_owned(), period))
}

#[must_use]
pub fn ad_product_id(listing_id: &str) -> String {
    format!("{AD_PREFIX}{listing_id}")
}

#[must_use]
pub fn ad_variant_id(listing_id: &str, p: BankPeriod) -> String {
    format!("{AD_PREFIX}{listing_id}:{}", p.as_str())
}

#[must_use]
pub fn ad_title(t: &str, l: Lang) -> String {
    match l {
        Lang::Vi => format!("Quảng cáo trên eno.vn: {t}"),
        Lang::En => format!("Ad on eno.vn: {t}"),
    }
}

#[must_use]
pub fn period_title(p: BankPeriod, l: Lang) -> String {
    match (l, p) {
        (Lang::Vi, _) => format!("{} ngày", p.days()),
        (Lang::En, BankPeriod::Week) => "1 week".to_owned(),
        (Lang::En, _) => format!("{} days", p.days()),
    }
}

#[derive(Clone, Debug)]
pub struct AdTarget {
    pub listing_id: String,
    pub title: String,
    pub image: Option<String>,
    pub url: String,
}

/// The request ids a lookup resolved to each period, in the order the periods were first named: `(id, match)`.
pub type Inputs = Vec<(BankPeriod, Vec<(String, &'static str)>)>;

pub(crate) fn inputs_json(inputs: &[(String, &'static str)]) -> Value {
    inputs
        .iter()
        .map(|(id, how)| json!({ "id": id, "match": how }))
        .collect()
}

/// The ad product. `lookup`: only the variants a request id resolved to, each with its correlation; without it all three.
#[must_use]
pub fn ad_product(t: &AdTarget, lang: Lang, lookup: Option<&Inputs>) -> Value {
    let title = &t.title;
    let plain = match lang {
        Lang::Vi => format!(
            "Đưa \"{title}\" vào các tin được tài trợ trên eno.vn trong 7, 30 hoặc 90 ngày. Thanh toán bằng chuyển khoản VietQR; quảng cáo chạy khi eno.vn xác nhận tiền đã đến. Chỉ cửa hàng sở hữu tin này mua được, khi đăng nhập trên eno.vn."
        ),
        Lang::En => format!(
            "Puts \"{title}\" among eno.vn's sponsored listings for 7, 30 or 90 days. Paid by VietQR bank transfer; the ad starts when eno.vn confirms the transfer. Only the listing's own shop can buy it, signed in on eno.vn."
        ),
    };
    let money = |amount: i64| json!({ "amount": amount, "currency": "VND" });
    let prices = BankPeriod::ALL.map(BankPeriod::price_vnd);
    let variants: Vec<Value> = BankPeriod::ALL
        .into_iter()
        .filter_map(|p| {
            let inputs = match lookup {
                Some(lookup) => Some(&lookup.iter().find(|(named, _)| *named == p)?.1),
                None => None,
            };
            let mut variant = json!({
                "id": ad_variant_id(&t.listing_id, p),
                "title": period_title(p, lang),
                "description": { "plain": plain },
                "price": money(p.price_vnd()),
                "availability": { "available": true, "status": "in_stock" },
            });
            if let Some(inputs) = inputs {
                variant["inputs"] = inputs_json(inputs);
            }
            Some(variant)
        })
        .collect();
    let media = match t.image.as_deref() {
        Some(url) if !url.is_empty() => json!([{ "type": "image", "url": url }]),
        _ => json!([]),
    };
    let category = match lang {
        Lang::Vi => "Quảng cáo trên eno.vn",
        Lang::En => "Advertising on eno.vn",
    };
    json!({
        "id": ad_product_id(&t.listing_id),
        "title": ad_title(title, lang),
        "description": { "plain": plain },
        "url": t.url,
        "categories": [{ "value": category }],
        "price_range": {
            "min": money(prices.into_iter().min().unwrap_or_default()),
            "max": money(prices.into_iter().max().unwrap_or_default()),
        },
        "media": media,
        "tags": ["eno-ad"],
        "variants": variants,
    })
}

/// The listing an ad would run on, when eno.vn may show it and advertise it; else `None`. `search` is what the detail
/// read asks: only its database, scope and site address are used.
pub(crate) async fn target<E: Engine>(
    cx: &Cx,
    search: &SearchDeps<E>,
    listing_id: &str,
) -> Result<Option<AdTarget>, Error> {
    let args = Map::from_iter([("id".to_owned(), listing_id.into())]);
    let listing = match get_listing_details(search, &args, Surface::Site).await {
        Ok(out) => out.listing,
        Err(SearchError::Tool(_)) => return Ok(None),
        Err(SearchError::Internal(error)) => return Err(error),
    };
    if listing.status != "active" {
        return Ok(None);
    }
    // The shop of a listing the public read has just shown: its id only, for the ad checks, never returned.
    let seller: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT "sellerId" FROM "Listing" WHERE id = $1"#)
            .bind(&listing.id)
            .fetch_optional(&cx.db)
            .await
            .map_err(DbError::from)?;
    let Some(seller) = seller else {
        return Ok(None);
    };
    let check = check_ad_listing(cx, &listing.id, seller.as_deref().unwrap_or_default()).await;
    match check {
        Ok(Ok(_)) => Ok(Some(AdTarget {
            listing_id: listing.id,
            title: listing.title,
            image: listing.images.into_iter().next(),
            url: listing.url,
        })),
        Ok(Err(_)) => Ok(None),
        Err(AdError::Db(error)) => Err(error.into()),
        Err(error) => Err(Error::Other(error.to_string())),
    }
}

/// The detail read asks the feed nothing.
struct NoNeighbours;

impl Neighbours for NoNeighbours {
    fn rail_ids<'a>(
        &'a self,
        _: ListingWhere,
        _: i64,
        _: usize,
        _: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn pick_ad<'a>(
        &'a self,
        _: &'a ListingWhere,
        _: Option<&'a str>,
        _: DbTime,
        _: bool,
        _: bool,
    ) -> BoxFuture<'a, AdPick> {
        Box::pin(async {
            AdPick {
                listing: None,
                creative: None,
            }
        })
    }
}

/// `adTarget` for a caller that keeps no search of its own (the checkout). Nothing is remembered between calls.
pub async fn ad_target(cx: &Cx, listing_id: &str) -> Result<Option<AdTarget>, Error> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    let scope = EditionScope::new(cx.db.clone(), &edition);
    let feeds = FeedPayloads::new(cx, Feeds::new(cx, scope.clone()), Arc::new(NoNeighbours));
    target(cx, &SearchDeps::new(cx, scope, feeds), listing_id).await
}
