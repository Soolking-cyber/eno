//! `src/lib/listing-channels.ts`; unit `area:reach#1`, note `area-reach-1.md`.
//!
//! One listing revision as each surface treats it. The rules are those of the surfaces themselves. ⛔ `eligible` is our side only,
//! and nothing about the seller is in the output.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::edition::Edition;
use eno_core::storefront_gone::is_public_listing;
use eno_listings::listing_jsonld::{LdKind, ListingLdInput, listing_json_ld, listing_ld_kind};
use eno_listings::product_feed::{feed_categories, feed_listing_types, goods_feed_excluded};
use js_compat::date::to_iso_string;
use js_compat::url::encode_component;
use serde::Deserialize;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// `FEED_EXCLUDED_PRICE_UNITS` of `product-feed.ts`: a rate is not the price of a product.
const FEED_EXCLUDED_PRICE_UNITS: [&str; 4] = ["VND/hour", "VND/day", "VND/week", "VND/month"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListingChannels {
    pub listing_id: String,
    pub url: String,
    pub status: String,
    pub viewable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    pub currency: String,
    pub revised_at: String,
    pub channels: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelRow {
    pub id: String,
    pub title: String,
    pub description: String,
    pub currency: String,
    pub listing_type: String,
    pub category_slug: String,
    pub category_name: String,
    pub status: String,
    pub images: Vec<String>,
    pub price: f64,
    pub price_unit: Option<String>,
    pub subcategory_slug: Option<String>,
    pub condition: Option<String>,
    pub affiliate_url: Option<String>,
    pub shop_link: bool,
    pub verified: bool,
    pub in_scope: bool,
    pub in_sitemap: bool,
    pub in_last_sitemap: Option<bool>,
    pub updated_at_ms: i64,
    pub posted_at_ms: i64,
}

/// What other modules decide about a row: the product markup of its page and the rules of the goods feed.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    /// None: the page prints no Product. Else whether its Offer says in stock.
    pub ld_offered: Option<bool>,
    /// Type, category and title are all fit for the feed.
    pub feed_row: bool,
}

pub fn listing_public_url(id: &str, origin: &str) -> String {
    format!("{origin}/listings/{}", encode_component(id))
}

fn iso(ms: i64) -> String {
    to_iso_string(ms as f64).unwrap_or_default()
}

/// Lower-case hex of the SHA-256.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn imported(r: &ChannelRow) -> bool {
    r.affiliate_url
        .as_deref()
        .is_some_and(|url| !url.is_empty())
}

fn viewable(r: &ChannelRow) -> bool {
    r.in_scope && is_public_listing(r.verified, &r.status)
}

fn facts(r: &ChannelRow, origin: &str, now_ms: i64) -> Facts {
    let ld = (viewable(r)
        && listing_ld_kind(&r.listing_type, &r.category_slug) == Some(LdKind::Goods))
    .then(|| {
        let mut today = iso(now_ms);
        today.truncate(10);
        listing_json_ld(&ListingLdInput {
            id: r.id.clone(),
            url: listing_public_url(&r.id, origin),
            title: r.title.clone(),
            description: r.description.clone(),
            images: r.images.clone(),
            price: r.price,
            currency: r.currency.clone(),
            price_unit: r.price_unit.clone(),
            listing_type: r.listing_type.clone(),
            category_slug: r.category_slug.clone(),
            category_name: r.category_name.clone(),
            subcategory_slug: r.subcategory_slug.clone(),
            condition: r.condition.clone(),
            status: r.status.clone(),
            seller_id: "redacted".to_owned(),
            seller_name: "seller".to_owned(),
            seller_has_owner: true,
            seller_is_business: false,
            seller_official_partner: false,
            imported: imported(r),
            is_booking: false,
            brand_name: None,
            gtin: None,
            mpn: None,
            area_m2: None,
            year: None,
            mileage_km: None,
            attributes: None,
            district: None,
            city: None,
            posted_at: iso(r.posted_at_ms),
            today,
        })
    })
    .flatten();
    Facts {
        ld_offered: ld.map(|ld| {
            ld.get("offers")
                .and_then(|offers| offers.get("availability"))
                .and_then(Value::as_str)
                == Some("https://schema.org/InStock")
        }),
        feed_row: feed_listing_types(Edition::Marketplace).contains(&r.listing_type.as_str())
            && feed_categories(Edition::Marketplace).contains(&r.category_slug.as_str())
            && goods_feed_excluded(&[Some(r.title.as_str())]).is_none(),
    }
}

/// `origin` is `NEXT_PUBLIC_APP_URL`, or `https://eno.vn`.
pub fn listing_channels(r: &ChannelRow, origin: &str, now_ms: i64) -> ListingChannels {
    channels_from(r, origin, facts(r, origin, now_ms))
}

fn channel(name: &str, eligible: bool, offered: bool, reason: String) -> Value {
    json!({ "channel": name, "eligible": eligible, "offered": offered, "reason": reason })
}

/// [`listing_channels`] once the other modules have spoken.
pub fn channels_from(r: &ChannelRow, origin: &str, facts: Facts) -> ListingChannels {
    let live = r.verified && r.in_scope;
    let active = live && r.status == "active";
    let viewable = viewable(r);
    let state = if !r.verified {
        "not reviewed yet".to_owned()
    } else if r.status == "sold" || r.status == "active" {
        r.status.clone()
    } else {
        format!("status {}", r.status)
    };
    // The page's own builder is only asked about a page that can be opened.
    let ld = facts.ld_offered.filter(|_| viewable);
    let feed = active
        && !imported(r)
        && !r.shop_link
        && facts.feed_row
        && !FEED_EXCLUDED_PRICE_UNITS.contains(&r.price_unit.as_deref().unwrap_or_default())
        && r.price > 0.0;
    let in_sitemap = active && r.in_sitemap;
    let removal_due = !in_sitemap && r.in_last_sitemap == Some(true);
    let outside = if active {
        "live, but the sitemap leaves it out: a thin or repeated import, or an affiliate link"
    } else {
        &state
    };

    let html = if !viewable {
        format!("no public page ({state})")
    } else if !active {
        "public page, noindex (sold)".to_owned()
    } else if in_sitemap {
        "public page, indexable".to_owned()
    } else {
        "public page, not in the sitemap".to_owned()
    };
    let jsonld = match ld {
        Some(true) => "Product with an in-stock Offer".to_owned(),
        Some(false) => "Product states SoldOut".to_owned(),
        None if viewable => "no Product markup (not a priced goods listing)".to_owned(),
        None => format!("no Product markup ({state})"),
    };
    let feed_reason = if feed {
        "would be in the Google Shopping feed (our side only; Google has not been asked)".to_owned()
    } else if active {
        "not a feed row (category, type, unit, policy or link rule)".to_owned()
    } else {
        format!("not in the feed ({state})")
    };
    let mcp = if active {
        "returned by public search".to_owned()
    } else if viewable {
        "answers by id with status sold; not searchable".to_owned()
    } else {
        format!("not served ({state})")
    };
    let notify = if in_sitemap {
        "in the sitemap the notification job diffs".to_owned()
    } else if removal_due {
        format!("left the sitemap ({outside}): a removal notification is due")
    } else {
        let unknown = if r.in_last_sitemap.is_none() {
            "; whether a removal is due is unknown"
        } else {
            ""
        };
        format!("not in the sitemap ({outside}){unknown}")
    };
    let mut notification = Map::new();
    notification.insert("channel".to_owned(), json!("index_notification"));
    notification.insert("eligible".to_owned(), json!(in_sitemap));
    notification.insert("offered".to_owned(), json!(in_sitemap));
    if in_sitemap || r.in_last_sitemap.is_some() {
        let expected = if in_sitemap {
            "submit"
        } else if removal_due {
            "remove"
        } else {
            "none"
        };
        notification.insert("expected".to_owned(), json!(expected));
    }
    notification.insert("reason".to_owned(), json!(notify));

    ListingChannels {
        listing_id: r.id.clone(),
        url: listing_public_url(&r.id, origin),
        status: r.status.clone(),
        viewable,
        price: viewable.then_some(r.price),
        currency: r.currency.clone(),
        revision: viewable.then(|| revision_of(r)),
        revised_at: iso(r.updated_at_ms),
        channels: vec![
            channel("html", viewable, active, html),
            channel("jsonld", ld.is_some(), ld == Some(true), jsonld),
            channel("feed", feed, feed, feed_reason),
            channel("mcp", active, active, mcp),
            Value::Object(notification),
        ],
    }
}

/// A digest of everything a buyer can see or a feed can state, and of whether moderation passed it: 16 hex digits.
pub fn revision_of(r: &ChannelRow) -> String {
    let mut description = sha256_hex(r.description.as_bytes());
    description.truncate(12);
    let canon = json!([
        r.verified,
        r.title,
        r.price,
        r.currency,
        r.price_unit.as_deref().unwrap_or_default(),
        r.condition.as_deref().unwrap_or_default(),
        r.status,
        r.category_slug,
        r.subcategory_slug.as_deref().unwrap_or_default(),
        r.images.len(),
        description,
    ]);
    // A `Value` always prints.
    let canon = js_compat::json::stringify(&canon).unwrap_or_default();
    let mut digest = sha256_hex(canon.as_bytes());
    digest.truncate(16);
    digest
}

#[cfg(test)]
#[path = "listing_channels_tests.rs"]
mod tests;
