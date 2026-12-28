//! `src/lib/visa-shop.ts`; unit `shared:lib#66`, note `shared-lib-66.md`.
//!
//! The e-Visa shop: the listings of the desk's storefront are the products and `Listing.price`, in đồng, is the price.
//! Nothing is kept between calls (TypeScript memoises for one render only): a price must be live. A lookup that fails
//! is logged and reads as "nothing there".
//!
//! Others also import `VISA_SHOP_OWNER_EMAILS`: here [`visa_shop_owner_emails`].

use std::cmp::Ordering;

use eno_base::taxonomy::VISA_SUBCATEGORY_SLUG;
use eno_base::visa_eta::submission_gate;
use eno_base::visa_schema::{MAX_EVISA_VALIDITY_DAYS, date_defaults_for_start};
use eno_base::visa_speed::{
    VisaEntryType, VisaSpeedCode, VisaWindow, closed_visa_window, parse_visa_entry_type,
    parse_visa_speed_code,
};
use eno_db::{Db, DbError, DbTime, float15, sqlx};
use js_compat::order::{Collation, LocaleOrder, compare_utf16};
use js_compat::{json as js_json, number, text};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::Row;

use crate::cx::{Config, Cx, Error};

/// The account that owns the storefront when the setting names none.
const DEFAULT_OWNER: &str = "support@eno.forum";
/// A ceiling that only a mistake reaches.
const MAX_PRICE_VND: f64 = 2_000_000_000.0;
/// `externalId` of the hidden anchor listing that a case without a product sits on.
pub const VISA_GENERIC_ANCHOR_EXTERNAL_ID: &str = "visa:generic";

#[derive(Clone, Debug, PartialEq)]
pub struct VisaShopListing {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub description: String,
    pub price: f64,
    pub currency: String,
    pub price_unit: String,
    pub images: Vec<String>,
    pub verified: bool,
    pub status: String,
    pub external_id: Option<String>,
    pub entry_type: Option<VisaEntryType>,
    pub speed: Option<VisaSpeedCode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisaShopSeller {
    pub id: String,
    pub name: String,
    pub owner_id: Option<String>,
    pub avatar_url: Option<String>,
    pub avatar_color: String,
}

/// A product that can be sold, made from a listing. No dollar amount: a quote has a moment, a catalogue row has none.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisaShopProduct {
    pub listing_id: String,
    pub title: String,
    pub entry_type: Option<VisaEntryType>,
    pub speed: Option<VisaSpeedCode>,
    /// Whole đồng.
    pub price_vnd: i64,
    /// Always `VND`.
    pub currency: &'static str,
    pub window: VisaWindow,
}

/// `VISA_SHOP_OWNER_EMAILS`: the addresses of `VISA_SHOP_OWNER_EMAIL`. A value of commas names nobody.
#[must_use]
pub fn visa_shop_owner_emails(cfg: &Config) -> Vec<String> {
    cfg.get("VISA_SHOP_OWNER_EMAIL")
        .unwrap_or(DEFAULT_OWNER)
        .split(',')
        .map(|email| text::to_lower_case(text::trim(email)))
        .filter(|email| !email.is_empty())
        .collect()
}

async fn find_seller(db: &Db, emails: &[String]) -> Result<Option<VisaShopSeller>, DbError> {
    let row = sqlx::query(
        r#"SELECT s.id, s.name, s."ownerId"::text AS owner_id, s."avatarUrl" AS avatar_url, s."avatarColor" AS avatar_color
           FROM "Seller" s JOIN "Profile" p ON p.id = s."ownerId"
           WHERE p.email = ANY($1)
           ORDER BY s."memberSince" ASC, s.id ASC
           LIMIT 1"#,
    )
    .bind(emails)
    .fetch_optional(db)
    .await?;
    row.map(|row| {
        Ok(VisaShopSeller {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            owner_id: row.try_get("owner_id")?,
            avatar_url: row.try_get("avatar_url")?,
            avatar_color: row.try_get("avatar_color")?,
        })
    })
    .transpose()
}

/// `getVisaShopSeller`: the storefront owned by one of the addresses, the oldest first.
pub async fn visa_shop_seller(db: &Db, cfg: &Config) -> Option<VisaShopSeller> {
    match find_seller(db, &visa_shop_owner_emails(cfg)).await {
        Ok(seller) => seller,
        Err(error) => {
            tracing::error!(%error, "[visa-shop] seller lookup");
            None
        }
    }
}

/// `images`: a JSON list, of which the strings count.
fn images_of(stored: &str) -> Vec<String> {
    match js_json::parse(if stored.is_empty() { "[]" } else { stored }) {
        Ok(Value::Array(items)) => items
            .into_iter()
            .filter_map(|item| match item {
                Value::String(url) => Some(url),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `readVisaAttributes`: what the admin typed. Anything unexpected is "not set yet".
fn attributes_of(stored: Option<&str>) -> (Option<VisaEntryType>, Option<VisaSpeedCode>) {
    let parsed = stored.and_then(|text| js_json::parse(text).ok());
    let Some(Value::Object(blob)) = parsed else {
        return (None, None);
    };
    let word = |name: &str| blob.get(name).and_then(Value::as_str);
    (
        word("visaEntryType").and_then(parse_visa_entry_type),
        word("visaSpeed").and_then(parse_visa_speed_code),
    )
}

/// `compareCatalogue`: speed, entry type, price, id. What is not set sorts last.
fn compare_catalogue(
    a: &VisaShopListing,
    b: &VisaShopListing,
    ids: Option<&LocaleOrder>,
) -> Ordering {
    let speed = |l: &VisaShopListing| (l.speed.is_none(), l.speed);
    let entry = |l: &VisaShopListing| (l.entry_type.is_none(), l.entry_type);
    speed(a)
        .cmp(&speed(b))
        .then_with(|| entry(a).cmp(&entry(b)))
        // A difference that is no number counts as none.
        .then_with(|| {
            (a.price - b.price)
                .partial_cmp(&0.0)
                .unwrap_or(Ordering::Equal)
        })
        .then_with(|| match ids {
            Some(ids) => ids.compare(&a.id, &b.id),
            None => compare_utf16(&a.id, &b.id),
        })
}

/// A stable insertion sort: a price that is no number makes the order above inconsistent, which `sort_by` may answer
/// with a panic. There are at most 200 rows.
fn sort_catalogue(listings: Vec<VisaShopListing>) -> Vec<VisaShopListing> {
    let ids = LocaleOrder::new(Collation::Default);
    let mut sorted: Vec<VisaShopListing> = Vec::with_capacity(listings.len());
    for listing in listings {
        let at = sorted
            .iter()
            .rposition(|placed| {
                compare_catalogue(placed, &listing, ids.as_ref()) != Ordering::Greater
            })
            .map_or(0, |last| last + 1);
        sorted.insert(at, listing);
    }
    sorted
}

/// The storefront's rows: those of the visa subcategory and those that name none. 200 is a guard, not a page.
async fn find_listings(db: &Db, seller: &str) -> Result<Vec<VisaShopListing>, DbError> {
    let rows = sqlx::query(
        r#"SELECT id, "externalId" AS external_id, title, "titleVi" AS title_vi, description, price,
                  currency, "priceUnit" AS price_unit, images, verified, status, attributes
           FROM "Listing"
           WHERE "sellerId" = $1 AND ("subcategorySlug" = $2 OR "subcategorySlug" IS NULL)
           ORDER BY id
           LIMIT 200"#,
    )
    .bind(seller)
    .bind(VISA_SUBCATEGORY_SLUG)
    .fetch_all(db)
    .await?;
    rows.into_iter()
        .map(|row| {
            let attributes: Option<String> = row.try_get("attributes")?;
            let (entry_type, speed) = attributes_of(attributes.as_deref());
            Ok(VisaShopListing {
                id: row.try_get("id")?,
                title: row.try_get("title")?,
                title_vi: row.try_get("title_vi")?,
                description: row.try_get("description")?,
                price: float15(row.try_get("price")?),
                currency: row.try_get("currency")?,
                price_unit: row.try_get("price_unit")?,
                images: images_of(&row.try_get::<String, _>("images")?),
                verified: row.try_get("verified")?,
                status: row.try_get("status")?,
                external_id: row.try_get("external_id")?,
                entry_type,
                speed,
            })
        })
        .collect()
}

/// `getVisaShopListings`: every row of the storefront in catalogue order, also the hidden and unfinished ones.
pub async fn visa_shop_listings(db: &Db, cfg: &Config) -> Vec<VisaShopListing> {
    let Some(seller) = visa_shop_seller(db, cfg).await else {
        return Vec::new();
    };
    match find_listings(db, &seller.id).await {
        Ok(listings) => sort_catalogue(listings),
        Err(error) => {
            tracing::error!(%error, "[visa-shop] listings lookup");
            Vec::new()
        }
    }
}

/// `getVisaShopProductsForSale`: what a buyer may start a thread on.
pub async fn visa_shop_products_for_sale(db: &Db, cfg: &Config) -> Vec<VisaShopListing> {
    let mut listings = visa_shop_listings(db, cfg).await;
    listings.retain(|l| l.verified && l.status == "active");
    listings
}

/// `sellablePriceVnd`: whole đồng only, and nothing is converted.
fn sellable_price_vnd(price: f64, currency: &str) -> Option<i64> {
    let symbol = text::to_upper_case(text::trim(currency));
    let dong = matches!(symbol.as_str(), "₫" | "Đ" | "VND");
    let whole = price.is_finite() && price.fract() == 0.0;
    (dong && whole && price > 0.0 && price <= MAX_PRICE_VND).then_some(price as i64)
}

/// The products among listings that are for sale, at `now_ms`.
fn products_at(listings: Vec<VisaShopListing>, now_ms: f64) -> Vec<VisaShopProduct> {
    let product = |listing: VisaShopListing| {
        let Some(price_vnd) = sellable_price_vnd(listing.price, &listing.currency) else {
            tracing::error!(
                "[visa-shop] listing {} has an unsellable price ({} {}) — set a whole number of đồng",
                listing.id,
                number::to_string(listing.price),
                listing.currency
            );
            return None;
        };
        let window = match listing.speed {
            Some(speed) => submission_gate(speed.as_str(), now_ms, None),
            None => closed_visa_window(),
        };
        Some(VisaShopProduct {
            listing_id: listing.id,
            title: listing.title,
            entry_type: listing.entry_type,
            speed: listing.speed,
            price_vnd,
            currency: "VND",
            window,
        })
    };
    listings.into_iter().filter_map(product).collect()
}

/// `getVisaShopProducts`. A product without speed or entry type is listed with them empty and its window closed; one
/// whose price cannot be charged is left out.
pub async fn visa_shop_products(db: &Db, cfg: &Config) -> Vec<VisaShopProduct> {
    let now = DbTime::now();
    let listings = visa_shop_products_for_sale(db, cfg).await;
    products_at(listings, now.millis() as f64)
}

/// `resolveVisaProduct`: the authoritative price of a listing. `None`: no product, not for sale, or unusable.
pub async fn resolve_visa_product(
    db: &Db,
    cfg: &Config,
    listing_id: &str,
) -> Option<VisaShopProduct> {
    if listing_id.is_empty() {
        return None;
    }
    let products = visa_shop_products(db, cfg).await;
    products.into_iter().find(|p| p.listing_id == listing_id)
}

/// `isVisaProductReadyForAutoFill`.
#[must_use]
pub fn is_visa_product_ready_for_auto_fill(product: Option<&VisaShopProduct>) -> bool {
    product.is_some_and(|p| p.entry_type.is_some() && p.speed.is_some())
}

/// `visaPrefillForProduct`: the payload fields that the choice of a product decides, under the payload's names and in
/// TypeScript's order. `None` without an entry type.
#[must_use]
pub fn visa_prefill_for_product(
    entry_type: Option<VisaEntryType>,
    start_date: Option<&str>,
) -> Option<Map<String, Value>> {
    let entry_type = entry_type?;
    let mut prefill = Map::new();
    if let Some(start) = start_date.filter(|s| !s.is_empty()) {
        let dates = date_defaults_for_start(start);
        prefill.insert("visaValidFrom".into(), dates.visa_valid_from.into());
        prefill.insert("visaValidTo".into(), dates.visa_valid_to.into());
        prefill.insert("intendedEntryDate".into(), dates.intended_entry_date.into());
        prefill.insert("stayLengthDays".into(), dates.stay_length_days.into());
    }
    prefill.insert("entryType".into(), entry_type.as_str().into());
    prefill.insert("stayLengthDays".into(), MAX_EVISA_VALIDITY_DAYS.into());
    Some(prefill)
}

/// `isVisaShopListing`: any row of the catalogue, also a hidden one. Never charge on this answer. Never an error, as
/// in TypeScript.
pub async fn is_visa_shop_listing(cx: &Cx, listing_id: &str) -> Result<bool, Error> {
    if listing_id.is_empty() {
        return Ok(false);
    }
    let listings = visa_shop_listings(&cx.db, &cx.config).await;
    Ok(listings.iter().any(|l| l.id == listing_id))
}

/// `findVisaGenericAnchor`.
pub async fn find_visa_generic_anchor(db: &Db, cfg: &Config) -> Option<VisaShopListing> {
    let listings = visa_shop_listings(db, cfg).await;
    listings
        .into_iter()
        .find(|l| l.external_id.as_deref() == Some(VISA_GENERIC_ANCHOR_EXTERNAL_ID))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests;
