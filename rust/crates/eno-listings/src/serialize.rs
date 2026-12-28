//! `src/lib/serialize.ts`; unit `shared:lib#51`, note `shared-lib-51.md`.
//!
//! Database rows and what the site shows of them. The rows hold columns that must never leave the server (the owner's id, where a teacher
//! works, the tracker link on a card), so they have no `Serialize`, and their `Debug` prints the id only.
//!
//! Answers are written with `js_compat::json::stringify`, never `axum::Json`: a price of 12000000.0 has to read `12000000`.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use eno_base::affiliate_commission::is_commission_link;
use eno_base::eno_run_sellers::is_shop_link_seller;
use eno_base::job_pay_label::{JobPayLabel, card_job_pay};
use eno_base::price_unit::display_price_unit;
use eno_base::stale::listed_at;
use eno_base::storefront_avatar::storefront_avatar_url;
use eno_base::taxonomy::{category_description_for, takes_offers};
use eno_base::teachers_card_proof::{teacher_proof_facts, teacher_subject_facts};
use eno_base::teachers_constants::{IDENTITY_MARK_NOTICE_VERSION, TEACHER_LISTING_TYPE};
use eno_base::teachers_photo_focus::stored_photo_focus_y;
use eno_base::types::{
    CardSeller, ListingCategory, ListingSeller, NEW_LISTING_MS, SerializedListing,
    SerializedListingCard,
};
use eno_db::{DbTime, float15};
use js_compat::{json, text};
use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{FromRow, Row};

use crate::c_category_category_data::CategoryRow;
use crate::categories::SerializedCategory;
use crate::linked_seller::{is_unrated_storefront, partner_shown};
use crate::rental_facts::{CardFactsInput, card_home_facts};

/// How long a price drop shows, as `DROP.BADGE_MS` of `price-drop.ts`.
const DROP_BADGE_MS: i64 = 3 * 24 * 60 * 60 * 1000;

macro_rules! card_columns {
    ($mark:literal) => {
        concat!(
            r#"l."sellerId", l.id, l.title, l."titleVi", l.price, l."priceUnit", l.currency, l.negotiable,
 l."previousPrice", l."priceDropAt", l."urgentUntil", l.location, l.district, l.city, l.lat, l.lng, l.images, l.video, l."buildingKey",
 l."subcategorySlug", l."brandSlug", l.model, l.condition, l."marketPosition", l.verified, l."postedAt", l."savedCount", l."contactCount",
 l."createdAt", l."affiliateUrl", l."listingType", l.attributes, "#,
            $mark,
            r#", l."facetTokens", l."areaM2",
 c.id AS "category.id", c.name AS "category.name", c."nameVi" AS "category.nameVi", c.slug AS "category.slug", c.icon AS "category.icon",
 c.color AS "category.color", s."trustScore" AS "seller.trustScore", s."officialPartner" AS "seller.officialPartner",
 s."ownerId"::text AS "seller.ownerId", p."accountType" AS "owner.accountType""#
        )
    };
}
/// What [`CardRow`] reads, from [`LISTING_FROM`]. For every list of cards.
pub const CARD_COLUMNS: &str = card_columns!(r#"l."identityMarkNotice""#);
/// For a shelf of the home page, where no teacher stands, whose mark of a checked identity this column is.
pub const SHELF_COLUMNS: &str = card_columns!(r#"NULL::text AS "identityMarkNotice""#);

/// `$photo` is where the photo of the shop's owner comes from.
macro_rules! listing_columns {
    ($photo:literal) => {
        concat!(
            r#"l.id, l.title, l."titleVi", l.description, l."descriptionVi", l.price, l."priceUnit", l.currency, l.negotiable,
 l."previousPrice", l."affiliateUrl", l."affiliateDiscountCode", l."affiliateDiscountPercent", l."priceDropAt", l."urgentUntil", l.location,
 l.district, l.city, l.lat, l.lng, l.condition, l.images, l.video, l."categoryId", l."subcategorySlug", l."listingType", l."brandSlug",
 l.model, l."sellerId", l.verified, l.status, l."availabilityConfirmedAt", l."postedAt", l."createdAt", l.views, l."savedCount",
 l."contactCount", l.featured, l.attributes, l.year, l."mileageKm", l."engineL",
 c.id AS "category.id", c.name AS "category.name", c."nameVi" AS "category.nameVi", c.slug AS "category.slug", c.icon AS "category.icon",
 c.color AS "category.color", s.id AS "seller.id", s.name AS "seller.name", s."avatarColor" AS "seller.avatarColor",
 s."avatarUrl" AS "seller.avatarUrl", s.rating AS "seller.rating", s."reviewCount" AS "seller.reviewCount",
 s."verifiedSeller" AS "seller.verifiedSeller", s."officialPartner" AS "seller.officialPartner",
 s."affiliateDiscountCode" AS "seller.affiliateDiscountCode", s."affiliateDiscountPercent" AS "seller.affiliateDiscountPercent",
 s."trustTier" AS "seller.trustTier", s."trustScore" AS "seller.trustScore", s."responseRate" AS "seller.responseRate",
 s."responseTime" AS "seller.responseTime", s."memberSince" AS "seller.memberSince", s."ownerId"::text AS "seller.ownerId",
 p.id IS NOT NULL AS "owner.present", p."accountType" AS "owner.accountType", "#,
            $photo,
            r#" AS "owner.avatarUrl""#
        )
    };
}
/// What [`ListingRow`] reads, from [`LISTING_FROM`].
pub const LISTING_COLUMNS: &str = listing_columns!(r#"p."avatarUrl""#);
/// For a rail of the home page, which does not ask for the owner's photo: a person's shop without a picture shows none there.
pub const RAIL_COLUMNS: &str = listing_columns!("NULL::text");

pub const LISTING_FROM: &str = r#""Listing" l JOIN "Category" c ON c.id = l."categoryId" JOIN "Seller" s ON s.id = l."sellerId"
 LEFT JOIN "Profile" p ON p.id = s."ownerId""#;

/// What [`FeedRow`] reads, from [`FEED_FROM`]. ⛔ Never with a LIMIT: Google and Meta take a listing that is missing from the feed off sale.
/// Without the seller, whose phone and email have no place in a feed.
pub const FEED_COLUMNS: &str = r#"l.id, l.title, l."titleVi", l.description, l."descriptionVi", l.price, l.currency, l.condition, l.images,
 l."brandSlug", l.model, l.status, l."subcategorySlug", l.attributes, l."facetTokens", c.slug AS "category.slug", c.name AS "category.name""#;

pub const FEED_FROM: &str = r#""Listing" l JOIN "Category" c ON c.id = l."categoryId""#;

/// `RENTAL_FEED_SELECT`: what [`RentalFeedRow`] reads, from `"Listing" l`. The same rules as for [`FEED_COLUMNS`].
pub const RENTAL_FEED_COLUMNS: &str = r#"l.id, l.title, l."titleVi", l.description, l.price, l."priceUnit", l.currency, l.images, l."sellerId",
 l.status, l."subcategorySlug", l.attributes, l.city, l.district, l."areaM2""#;

pub type CategoryBits = ListingCategory;

/// The shop of a [`ListingRow`]. Its phone is not read.
#[derive(Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct SellerRow {
    pub id: String,
    pub name: String,
    pub avatar_color: String,
    pub avatar_url: Option<String>,
    pub rating: f64,
    pub review_count: i32,
    pub verified_seller: bool,
    pub official_partner: bool,
    pub affiliate_discount_code: Option<String>,
    pub affiliate_discount_percent: Option<i32>,
    pub trust_tier: String,
    pub trust_score: i32,
    pub response_rate: i32,
    pub response_time: String,
    pub member_since: DbTime,
    pub owner_id: Option<String>,
}

/// The shop's owner. Which of it a caller shows differs: most lists drop `avatar_url`, `/api/account` and the dashboard the whole owner.
#[derive(Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct OwnerBits {
    pub account_type: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct ListingRow {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub description: String,
    pub description_vi: Option<String>,
    pub price: f64,
    pub price_unit: String,
    pub currency: String,
    pub negotiable: bool,
    pub previous_price: Option<f64>,
    pub affiliate_url: Option<String>,
    pub affiliate_discount_code: Option<String>,
    pub affiliate_discount_percent: Option<i32>,
    pub price_drop_at: Option<DbTime>,
    pub urgent_until: Option<DbTime>,
    pub location: String,
    pub district: Option<String>,
    pub city: String,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub condition: Option<String>,
    /// JSON text.
    pub images: String,
    pub video: Option<String>,
    pub category_id: String,
    pub subcategory_slug: Option<String>,
    pub listing_type: String,
    pub brand_slug: Option<String>,
    pub model: Option<String>,
    pub seller_id: String,
    pub verified: bool,
    pub status: String,
    pub availability_confirmed_at: Option<DbTime>,
    pub posted_at: DbTime,
    pub created_at: DbTime,
    pub views: i32,
    pub saved_count: i32,
    pub contact_count: i32,
    pub featured: bool,
    /// JSON text.
    pub attributes: Option<String>,
    pub year: Option<i32>,
    pub mileage_km: Option<i32>,
    pub engine_l: Option<f64>,
    pub category: CategoryBits,
    pub seller: SellerRow,
    pub owner: Option<OwnerBits>,
}

#[derive(Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct CardSellerRow {
    pub trust_score: i32,
    pub official_partner: bool,
    pub owner_id: Option<String>,
    pub owner_account_type: Option<String>,
}

#[derive(Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct CardRow {
    pub seller_id: String,
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub price: f64,
    pub price_unit: String,
    pub currency: String,
    pub negotiable: bool,
    pub previous_price: Option<f64>,
    pub price_drop_at: Option<DbTime>,
    pub urgent_until: Option<DbTime>,
    pub location: String,
    pub district: Option<String>,
    pub city: String,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    /// JSON text.
    pub images: String,
    pub video: Option<String>,
    pub building_key: Option<String>,
    pub subcategory_slug: Option<String>,
    pub brand_slug: Option<String>,
    pub model: Option<String>,
    pub condition: Option<String>,
    pub market_position: Option<String>,
    pub verified: bool,
    pub posted_at: DbTime,
    pub saved_count: i32,
    pub contact_count: i32,
    pub created_at: DbTime,
    pub affiliate_url: Option<String>,
    pub listing_type: String,
    /// JSON text. Only a few facts of it reach a card.
    pub attributes: Option<String>,
    /// The version of the rule under which the identity mark was last shown.
    pub identity_mark_notice: Option<String>,
    /// Also holds where a teacher works.
    pub facet_tokens: Option<String>,
    pub area_m2: Option<f64>,
    pub category: CategoryBits,
    pub seller: CardSellerRow,
}

/// A row of the Google, Meta and ChatGPT feeds; `I` is the stored text of the pictures or the list read from it.
#[derive(Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct FeedRow<I = String> {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub description: String,
    pub description_vi: Option<String>,
    pub price: f64,
    pub currency: String,
    pub condition: Option<String>,
    pub images: I,
    pub brand_slug: Option<String>,
    pub model: Option<String>,
    pub status: String,
    pub subcategory_slug: Option<String>,
    pub attributes: Option<String>,
    pub facet_tokens: Option<String>,
    pub category_slug: String,
    pub category_name: String,
}

pub type SerializedFeedListing = FeedRow<Vec<Value>>;

/// A row of the feed of flats to rent. The seller's id says whether a bare `VND` is a monthly rent.
#[derive(Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct RentalFeedRow<I = String> {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub description: String,
    pub price: f64,
    pub price_unit: String,
    pub currency: String,
    pub images: I,
    pub seller_id: String,
    pub status: String,
    pub subcategory_slug: Option<String>,
    pub attributes: Option<String>,
    pub city: String,
    pub district: Option<String>,
    pub area_m2: Option<f64>,
}

pub type SerializedRentalFeedListing = RentalFeedRow<Vec<String>>;

/// `Listing.images` is JSON but no list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadImages;

impl fmt::Display for BadImages {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Listing.images is not a list")
    }
}

impl std::error::Error for BadImages {}

macro_rules! debug_prints_the_id {
    ($($row:ty),*) => {$(
        impl fmt::Debug for $row {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($row)).field("id", &self.id).finish_non_exhaustive()
            }
        }
    )*};
}
debug_prints_the_id!(
    SellerRow,
    ListingRow,
    CardRow,
    FeedRow,
    SerializedFeedListing,
    RentalFeedRow,
    SerializedRentalFeedListing
);

impl fmt::Debug for OwnerBits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OwnerBits")
    }
}

impl fmt::Debug for CardSellerRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CardSellerRow")
    }
}

fn float(row: &PgRow, column: &str) -> sqlx::Result<f64> {
    row.try_get(column).map(float15)
}

fn maybe_float(row: &PgRow, column: &str) -> sqlx::Result<Option<f64>> {
    Ok(row.try_get::<Option<f64>, _>(column)?.map(float15))
}

fn category_of(row: &PgRow) -> sqlx::Result<CategoryBits> {
    Ok(CategoryBits {
        id: row.try_get("category.id")?,
        name: row.try_get("category.name")?,
        name_vi: row.try_get("category.nameVi")?,
        slug: row.try_get("category.slug")?,
        icon: row.try_get("category.icon")?,
        color: row.try_get("category.color")?,
    })
}

impl FromRow<'_, PgRow> for ListingRow {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        let owner = row
            .try_get::<bool, _>("owner.present")?
            .then(|| {
                Ok::<_, sqlx::Error>(OwnerBits {
                    account_type: row.try_get("owner.accountType")?,
                    avatar_url: row.try_get("owner.avatarUrl")?,
                })
            })
            .transpose()?;
        Ok(Self {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            title_vi: row.try_get("titleVi")?,
            description: row.try_get("description")?,
            description_vi: row.try_get("descriptionVi")?,
            price: float(row, "price")?,
            price_unit: row.try_get("priceUnit")?,
            currency: row.try_get("currency")?,
            negotiable: row.try_get("negotiable")?,
            previous_price: maybe_float(row, "previousPrice")?,
            affiliate_url: row.try_get("affiliateUrl")?,
            affiliate_discount_code: row.try_get("affiliateDiscountCode")?,
            affiliate_discount_percent: row.try_get("affiliateDiscountPercent")?,
            price_drop_at: row.try_get("priceDropAt")?,
            urgent_until: row.try_get("urgentUntil")?,
            location: row.try_get("location")?,
            district: row.try_get("district")?,
            city: row.try_get("city")?,
            lat: maybe_float(row, "lat")?,
            lng: maybe_float(row, "lng")?,
            condition: row.try_get("condition")?,
            images: row.try_get("images")?,
            video: row.try_get("video")?,
            category_id: row.try_get("categoryId")?,
            subcategory_slug: row.try_get("subcategorySlug")?,
            listing_type: row.try_get("listingType")?,
            brand_slug: row.try_get("brandSlug")?,
            model: row.try_get("model")?,
            seller_id: row.try_get("sellerId")?,
            verified: row.try_get("verified")?,
            status: row.try_get("status")?,
            availability_confirmed_at: row.try_get("availabilityConfirmedAt")?,
            posted_at: row.try_get("postedAt")?,
            created_at: row.try_get("createdAt")?,
            views: row.try_get("views")?,
            saved_count: row.try_get("savedCount")?,
            contact_count: row.try_get("contactCount")?,
            featured: row.try_get("featured")?,
            attributes: row.try_get("attributes")?,
            year: row.try_get("year")?,
            mileage_km: row.try_get("mileageKm")?,
            engine_l: maybe_float(row, "engineL")?,
            category: category_of(row)?,
            seller: SellerRow {
                id: row.try_get("seller.id")?,
                name: row.try_get("seller.name")?,
                avatar_color: row.try_get("seller.avatarColor")?,
                avatar_url: row.try_get("seller.avatarUrl")?,
                rating: float(row, "seller.rating")?,
                review_count: row.try_get("seller.reviewCount")?,
                verified_seller: row.try_get("seller.verifiedSeller")?,
                official_partner: row.try_get("seller.officialPartner")?,
                affiliate_discount_code: row.try_get("seller.affiliateDiscountCode")?,
                affiliate_discount_percent: row.try_get("seller.affiliateDiscountPercent")?,
                trust_tier: row.try_get("seller.trustTier")?,
                trust_score: row.try_get("seller.trustScore")?,
                response_rate: row.try_get("seller.responseRate")?,
                response_time: row.try_get("seller.responseTime")?,
                member_since: row.try_get("seller.memberSince")?,
                owner_id: row.try_get("seller.ownerId")?,
            },
            owner,
        })
    }
}

impl FromRow<'_, PgRow> for CardRow {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            seller_id: row.try_get("sellerId")?,
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            title_vi: row.try_get("titleVi")?,
            price: float(row, "price")?,
            price_unit: row.try_get("priceUnit")?,
            currency: row.try_get("currency")?,
            negotiable: row.try_get("negotiable")?,
            previous_price: maybe_float(row, "previousPrice")?,
            price_drop_at: row.try_get("priceDropAt")?,
            urgent_until: row.try_get("urgentUntil")?,
            location: row.try_get("location")?,
            district: row.try_get("district")?,
            city: row.try_get("city")?,
            lat: maybe_float(row, "lat")?,
            lng: maybe_float(row, "lng")?,
            images: row.try_get("images")?,
            video: row.try_get("video")?,
            building_key: row.try_get("buildingKey")?,
            subcategory_slug: row.try_get("subcategorySlug")?,
            brand_slug: row.try_get("brandSlug")?,
            model: row.try_get("model")?,
            condition: row.try_get("condition")?,
            market_position: row.try_get("marketPosition")?,
            verified: row.try_get("verified")?,
            posted_at: row.try_get("postedAt")?,
            saved_count: row.try_get("savedCount")?,
            contact_count: row.try_get("contactCount")?,
            created_at: row.try_get("createdAt")?,
            affiliate_url: row.try_get("affiliateUrl")?,
            listing_type: row.try_get("listingType")?,
            attributes: row.try_get("attributes")?,
            identity_mark_notice: row.try_get("identityMarkNotice")?,
            facet_tokens: row.try_get("facetTokens")?,
            area_m2: maybe_float(row, "areaM2")?,
            category: category_of(row)?,
            seller: CardSellerRow {
                trust_score: row.try_get("seller.trustScore")?,
                official_partner: row.try_get("seller.officialPartner")?,
                owner_id: row.try_get("seller.ownerId")?,
                owner_account_type: row.try_get("owner.accountType")?,
            },
        })
    }
}

impl FromRow<'_, PgRow> for FeedRow {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            title_vi: row.try_get("titleVi")?,
            description: row.try_get("description")?,
            description_vi: row.try_get("descriptionVi")?,
            price: float(row, "price")?,
            currency: row.try_get("currency")?,
            condition: row.try_get("condition")?,
            images: row.try_get("images")?,
            brand_slug: row.try_get("brandSlug")?,
            model: row.try_get("model")?,
            status: row.try_get("status")?,
            subcategory_slug: row.try_get("subcategorySlug")?,
            attributes: row.try_get("attributes")?,
            facet_tokens: row.try_get("facetTokens")?,
            category_slug: row.try_get("category.slug")?,
            category_name: row.try_get("category.name")?,
        })
    }
}

impl FromRow<'_, PgRow> for RentalFeedRow {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            title_vi: row.try_get("titleVi")?,
            description: row.try_get("description")?,
            price: float(row, "price")?,
            price_unit: row.try_get("priceUnit")?,
            currency: row.try_get("currency")?,
            images: row.try_get("images")?,
            seller_id: row.try_get("sellerId")?,
            status: row.try_get("status")?,
            subcategory_slug: row.try_get("subcategorySlug")?,
            attributes: row.try_get("attributes")?,
            city: row.try_get("city")?,
            district: row.try_get("district")?,
            area_m2: maybe_float(row, "areaM2")?,
        })
    }
}

/// Stored JSON text. `None`: nothing there or broken, take your fallback. The text `null` is `Some(Value::Null)`.
#[must_use]
pub fn safe_parse(value: Option<&str>) -> Option<Value> {
    value
        .filter(|text| !text.is_empty())
        .and_then(|text| json::parse(text).ok())
}

/// The pictures as stored; broken text is no pictures.
fn stored_images(images: &str) -> Result<Vec<Value>, BadImages> {
    match safe_parse(Some(images)) {
        None => Ok(Vec::new()),
        Some(Value::Array(images)) => Ok(images),
        Some(_) => Err(BadImages),
    }
}

/// Pictures of the old test data point to a dead site: they get another address, always the same for the same picture.
fn fix_mock_image(url: String) -> String {
    if !url.contains("loremflickr.com") {
        return url;
    }
    let lock = url.match_indices("lock=").find_map(|(at, found)| {
        let rest = &url[at + found.len()..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        (end > 0).then(|| rest[..end].to_owned())
    });
    let seed = lock.unwrap_or_else(|| {
        let hash = url.chars().fold(7_i32, |hash, c| {
            // `[...u]` takes whole characters, `charCodeAt(0)` the first half of one.
            let unit = c.encode_utf16(&mut [0; 2])[0];
            hash.wrapping_mul(31).wrapping_add(i32::from(unit))
        });
        hash.unsigned_abs().to_string()
    });
    format!("https://picsum.photos/seed/eno{seed}/600/450")
}

fn shown_images(images: Vec<Value>) -> Vec<Value> {
    let shown = |image| match image {
        Value::String(url) => Value::String(fix_mock_image(url)),
        other => other,
    };
    images.into_iter().map(shown).collect()
}

/// The price before the drop, while the drop is shown.
fn active_drop_anchor(
    previous: Option<f64>,
    dropped: Option<DbTime>,
    price: f64,
    now: DbTime,
) -> Option<f64> {
    let (previous, dropped) = (previous?, dropped?);
    let live = previous > price && now.millis() - dropped.millis() < DROP_BADGE_MS;
    live.then_some(previous)
}

fn has_text(text: Option<&str>) -> bool {
    text.is_some_and(|text| !text.is_empty())
}

fn iso(time: Option<DbTime>) -> Option<String> {
    time.map(|time| time.to_string())
}

/// What the rules of other files say about a listing and its shop.
#[derive(Clone, Debug)]
struct Shown {
    price_unit: String,
    sponsored: bool,
    /// Not the stored flag: false on a listing that links out.
    partner: bool,
    unrated: bool,
    listed: DbTime,
}

/// [`Shown`] of a [`ListingRow`] or a [`CardRow`], which name these columns alike.
macro_rules! shown {
    ($l:expr) => {{
        let l = $l;
        let (seller, link) = (Some(l.seller_id.as_str()), l.affiliate_url.as_deref());
        let shop_link = is_shop_link_seller(seller);
        let partner = partner_shown(Some(l.seller.official_partner), has_text(link) || shop_link);
        Shown {
            price_unit: display_price_unit(&l.price_unit, seller).to_owned(),
            sponsored: is_commission_link(link) || shop_link,
            partner,
            unrated: is_unrated_storefront(l.seller.owner_id.as_deref(), partner) || shop_link,
            listed: listed_at(l.posted_at, Some(l.created_at), Some(&l.listing_type)),
        }
    }};
}

/// A whole listing, for its page and the API.
///
/// # Errors
/// [`BadImages`].
pub fn serialize_listing(l: &ListingRow, now: DbTime) -> Result<SerializedListing, BadImages> {
    let owner = l.owner.as_ref().map(OwnerBits::photo_and_type);
    let avatar = storefront_avatar_url(l.seller.avatar_url.as_deref(), owner);
    listing(l, now, shown!(l), avatar.map(str::to_owned))
}

impl OwnerBits {
    /// The owner as [`storefront_avatar_url`] takes it: the photo first, then the account type.
    fn photo_and_type(&self) -> (Option<&str>, Option<&str>) {
        (self.avatar_url.as_deref(), self.account_type.as_deref())
    }
}

fn listing(
    l: &ListingRow,
    now: DbTime,
    shown: Shown,
    avatar_url: Option<String>,
) -> Result<SerializedListing, BadImages> {
    let images = shown_images(stored_images(&l.images)?);
    let prev_price = active_drop_anchor(l.previous_price, l.price_drop_at, l.price, now);
    let dropped = l.price_drop_at.filter(|_| prev_price.is_some());
    let drop_ends = dropped.and_then(|at| DbTime::from_millis(at.millis() + DROP_BADGE_MS));
    let s = &l.seller;
    Ok(SerializedListing {
        id: l.id.clone(),
        title: l.title.clone(),
        title_vi: l.title_vi.clone(),
        description_vi: l.description_vi.clone(),
        description: l.description.clone(),
        price: l.price,
        price_unit: shown.price_unit,
        is_partner_booking: has_text(l.affiliate_url.as_deref()),
        is_sponsored: shown.sponsored,
        currency: l.currency.clone(),
        negotiable: takes_offers(l.negotiable, Some(&l.listing_type)),
        affiliate_url: l.affiliate_url.clone(),
        affiliate_discount_code: l.affiliate_discount_code.clone(),
        affiliate_discount_percent: l.affiliate_discount_percent,
        prev_price,
        price_drop_at: iso(dropped),
        drop_expires_at: iso(drop_ends),
        urgent: l.urgent_until.is_some_and(|until| until > now),
        urgent_until: iso(l.urgent_until),
        location: l.location.clone(),
        district: l.district.clone(),
        city: l.city.clone(),
        lat: l.lat,
        lng: l.lng,
        condition: l.condition.clone(),
        images,
        video: l.video.clone(),
        category_id: l.category_id.clone(),
        subcategory_slug: l.subcategory_slug.clone(),
        brand_slug: l.brand_slug.clone(),
        model: l.model.clone(),
        listing_type: l.listing_type.clone(),
        category: l.category.clone(),
        seller_id: l.seller_id.clone(),
        seller: ListingSeller {
            id: s.id.clone(),
            name: s.name.clone(),
            avatar_color: s.avatar_color.clone(),
            avatar_url,
            rating: s.rating,
            review_count: s.review_count,
            verified_seller: s.verified_seller,
            official_partner: shown.partner,
            affiliate_discount_code: s.affiliate_discount_code.clone(),
            affiliate_discount_percent: s.affiliate_discount_percent,
            trust_tier: s.trust_tier.clone(),
            trust_score: s.trust_score,
            response_rate: s.response_rate,
            response_time: s.response_time.clone(),
            member_since: s.member_since.to_string(),
            phone: None,
            is_business: is_business(l.owner.as_ref().and_then(|o| o.account_type.as_deref())),
            unrated: shown.unrated,
        },
        verified: l.verified,
        status: l.status.clone(),
        // ⛔ Always null: the columns hold eno's own licence stamp.
        verification_method: None,
        verified_at: None,
        verified_by: None,
        verification_notes: None,
        posted_at: shown.listed.to_string(),
        is_new: is_new(shown.listed, now),
        views: l.views,
        saved_count: l.saved_count,
        contact_count: l.contact_count,
        availability_confirmed_at: iso(l.availability_confirmed_at),
        featured: l.featured,
        attributes: safe_parse(l.attributes.as_deref()).unwrap_or_default(),
        year: l.year,
        mileage_km: l.mileage_km,
        engine_l: l.engine_l,
        title_i18n: None,
    })
}

fn is_business(account_type: Option<&str>) -> bool {
    account_type == Some("business")
}

fn is_new(listed: DbTime, now: DbTime) -> bool {
    now.millis() - listed.millis() < NEW_LISTING_MS
}

/// What the rules of other files read out of the private columns, for the cards that show it.
#[derive(Clone, Debug, Default)]
struct CardFacts {
    teacher_proof: Option<Vec<String>>,
    teacher_subjects: Option<Vec<String>>,
    photo_focus_y: Option<f64>,
    home: Option<Value>,
}

impl CardFacts {
    fn of(l: &CardRow, first_image: Option<&str>) -> Self {
        let slugs = |slugs: Vec<&str>| slugs.into_iter().map(str::to_owned).collect();
        let tokens = l.facet_tokens.as_deref();
        let mut facts = Self::default();
        if l.listing_type == TEACHER_LISTING_TYPE {
            facts.teacher_proof = teacher_proof_facts(tokens).map(slugs);
            facts.teacher_subjects = teacher_subject_facts(tokens).map(slugs);
            facts.photo_focus_y = stored_photo_focus_y(l.attributes.as_deref(), first_image);
        }
        if l.category.slug == "rentals" {
            let home = card_home_facts(&CardFactsInput {
                category_slug: Some(l.category.slug.clone()),
                subcategory_slug: l.subcategory_slug.clone(),
                listing_type: Some(l.listing_type.clone()),
                currency: Some(l.currency.clone()),
                attributes: match safe_parse(l.attributes.as_deref()) {
                    Some(Value::Object(attributes)) => Some(attributes),
                    _ => None,
                },
                area_m2: l.area_m2,
            });
            facts.home = home.and_then(|home| serde_json::to_value(home).ok());
        }
        facts
    }
}

/// A listing on a card. Facts that only some cards have are absent from the others, so that these do not grow.
///
/// # Errors
/// [`BadImages`].
pub fn serialize_listing_card(
    l: &CardRow,
    now: DbTime,
) -> Result<SerializedListingCard, BadImages> {
    let images = stored_images(&l.images)?;
    let facts = CardFacts::of(l, images.first().and_then(Value::as_str));
    Ok(card(l, now, images, shown!(l), facts))
}

fn card(
    l: &CardRow,
    now: DbTime,
    images: Vec<Value>,
    shown: Shown,
    facts: CardFacts,
) -> SerializedListingCard {
    let job = (l.listing_type == "job").then(|| JobFacts::of(l));
    // ⛔ Never false, and never the version: an older one shows nothing.
    let identity_mark = l.listing_type == TEACHER_LISTING_TYPE
        && l.identity_mark_notice.as_deref() == Some(IDENTITY_MARK_NOTICE_VERSION);
    SerializedListingCard {
        id: l.id.clone(),
        seller_id: l.seller_id.clone(),
        title: l.title.clone(),
        title_vi: l.title_vi.clone(),
        price: l.price,
        price_unit: shown.price_unit,
        is_partner_booking: has_text(l.affiliate_url.as_deref()),
        is_sponsored: shown.sponsored,
        listing_type: l.listing_type.clone(),
        job_pay: job.as_ref().and_then(|job| job.pay),
        job_type: job.as_ref().map(|job| job.kind.clone()),
        job_employer: job.map(|job| job.employer),
        identity_mark: identity_mark.then_some(true),
        teacher_proof: facts.teacher_proof,
        teacher_subjects: facts.teacher_subjects,
        photo_focus_y: facts.photo_focus_y,
        home_facts: facts.home,
        currency: l.currency.clone(),
        negotiable: takes_offers(l.negotiable, Some(&l.listing_type)),
        prev_price: active_drop_anchor(l.previous_price, l.price_drop_at, l.price, now),
        urgent: l.urgent_until.is_some_and(|until| until > now),
        urgent_until: iso(l.urgent_until),
        location: l.location.clone(),
        district: l.district.clone(),
        city: l.city.clone(),
        lat: l.lat,
        lng: l.lng,
        building_key: l.building_key.clone(),
        subcategory_slug: l.subcategory_slug.clone(),
        images: shown_images(images),
        video: l.video.clone(),
        brand_slug: l.brand_slug.clone(),
        model: l.model.clone(),
        condition: l.condition.clone(),
        // Only the good news: "above market" is never told.
        good_price: l.market_position.as_deref() == Some("low"),
        verified: l.verified,
        posted_at: shown.listed.to_string(),
        is_new: is_new(shown.listed, now),
        saved_count: l.saved_count,
        contact_count: l.contact_count,
        category: l.category.clone(),
        seller: CardSeller {
            trust_score: l.seller.trust_score,
            is_business: is_business(l.seller.owner_account_type.as_deref()),
            official_partner: shown.partner,
            unrated: shown.unrated,
        },
        match_class: None,
        title_i18n: None,
        ad_id: None,
    }
}

/// What a job's card says of its attributes.
struct JobFacts {
    kind: Option<String>,
    /// Of a linked job only: an employer's own job says "negotiable" instead.
    employer: Option<String>,
    pay: Option<JobPayLabel>,
}

impl JobFacts {
    fn of(l: &CardRow) -> Self {
        let linked = has_text(l.affiliate_url.as_deref());
        let attributes = safe_parse(l.attributes.as_deref()).unwrap_or_default();
        let words = |key| attributes.get(key).and_then(Value::as_str);
        let employer = words("employer").filter(|_| linked).map(|name| {
            let words = name.split(text::is_space).filter(|word| !word.is_empty());
            words.collect::<Vec<_>>().join(" ")
        });
        // An employer's own job without a price is "negotiable", whatever an older line or title says.
        let pay = (linked || l.price != 0.0)
            .then(|| {
                card_job_pay(
                    &l.title,
                    attributes.get("salaryText"),
                    l.price,
                    &l.price_unit,
                )
            })
            .flatten();
        Self {
            kind: words("jobtype")
                .filter(|kind| text::utf16_len(kind) <= 32)
                .map(str::to_owned),
            employer: employer.filter(|name| !name.is_empty() && text::utf16_len(name) <= 120),
            pay,
        }
    }
}

/// A category for the pickers of the post form and the dashboard. Only the home page counts listings, so the count here is 0.
#[must_use]
pub fn serialize_category_basic(c: &CategoryRow) -> SerializedCategory {
    SerializedCategory {
        id: c.id.clone(),
        name: c.name.clone(),
        name_vi: c.name_vi.clone(),
        slug: c.slug.clone(),
        icon: c.icon.clone(),
        color: c.color.clone(),
        description: category_description_for(&c.slug, c.description.as_deref(), true),
        verified_count: 0,
    }
}

/// # Errors
/// [`BadImages`]: one such row fails the whole feed, as in TypeScript.
pub fn serialize_feed_listing(l: FeedRow) -> Result<SerializedFeedListing, BadImages> {
    Ok(FeedRow {
        images: shown_images(stored_images(&l.images)?),
        id: l.id,
        title: l.title,
        title_vi: l.title_vi,
        description: l.description,
        description_vi: l.description_vi,
        price: l.price,
        currency: l.currency,
        condition: l.condition,
        brand_slug: l.brand_slug,
        model: l.model,
        status: l.status,
        subcategory_slug: l.subcategory_slug,
        attributes: l.attributes,
        facet_tokens: l.facet_tokens,
        category_slug: l.category_slug,
        category_name: l.category_name,
    })
}

/// Never fails: a row without a list of pictures has none, and the feed leaves it out.
#[must_use]
pub fn serialize_rental_feed_listing(l: RentalFeedRow) -> SerializedRentalFeedListing {
    let images = stored_images(&l.images).unwrap_or_default();
    let urls = images.into_iter().filter_map(|image| match image {
        Value::String(url) => Some(fix_mock_image(url)),
        _ => None,
    });
    RentalFeedRow {
        images: urls.collect(),
        id: l.id,
        title: l.title,
        title_vi: l.title_vi,
        description: l.description,
        price: l.price,
        price_unit: l.price_unit,
        currency: l.currency,
        seller_id: l.seller_id,
        status: l.status,
        subcategory_slug: l.subcategory_slug,
        attributes: l.attributes,
        city: l.city,
        district: l.district,
        area_m2: l.area_m2,
    }
}

#[cfg(test)]
#[path = "serialize_tests.rs"]
mod tests;
