//! The rows Prisma returns for the benchmark's reads, flat: `seller.owner.accountType` is Prisma's nested key.

use eno_db::{DbTime, float15, sqlx::types::Uuid};
use serde::{Serialize, Serializer};

// Prisma's driver reads floats as text with fifteen digits; the comparison is on what a page would show.
fn number<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_f64(float15(*value))
}

fn maybe_number<S: Serializer>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    value.map(float15).serialize(serializer)
}

#[derive(Serialize)]
pub struct Listing {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "title")]
    pub title: String,
    #[serde(rename = "titleVi")]
    pub title_vi: Option<String>,
    #[serde(rename = "description")]
    pub description: String,
    #[serde(rename = "descriptionVi")]
    pub description_vi: Option<String>,
    #[serde(rename = "price", serialize_with = "number")]
    pub price: f64,
    #[serde(rename = "priceUnit")]
    pub price_unit: String,
    #[serde(rename = "currency")]
    pub currency: String,
    #[serde(rename = "negotiable")]
    pub negotiable: bool,
    #[serde(rename = "previousPrice", serialize_with = "maybe_number")]
    pub previous_price: Option<f64>,
    #[serde(rename = "affiliateUrl")]
    pub affiliate_url: Option<String>,
    #[serde(rename = "affiliateDiscountCode")]
    pub affiliate_discount_code: Option<String>,
    #[serde(rename = "affiliateDiscountPercent")]
    pub affiliate_discount_percent: Option<i32>,
    #[serde(rename = "priceDropAt")]
    pub price_drop_at: Option<DbTime>,
    #[serde(rename = "lowestNotifiedPrice", serialize_with = "maybe_number")]
    pub lowest_notified_price: Option<f64>,
    #[serde(rename = "priceDropNotifiedAt")]
    pub price_drop_notified_at: Option<DbTime>,
    #[serde(rename = "urgentUntil")]
    pub urgent_until: Option<DbTime>,
    #[serde(rename = "location")]
    pub location: String,
    #[serde(rename = "district")]
    pub district: Option<String>,
    #[serde(rename = "city")]
    pub city: String,
    #[serde(rename = "lat", serialize_with = "maybe_number")]
    pub lat: Option<f64>,
    #[serde(rename = "lng", serialize_with = "maybe_number")]
    pub lng: Option<f64>,
    #[serde(rename = "condition")]
    pub condition: Option<String>,
    #[serde(rename = "images")]
    pub images: String,
    #[serde(rename = "video")]
    pub video: Option<String>,
    #[serde(rename = "categoryId")]
    pub category_id: String,
    #[serde(rename = "subcategorySlug")]
    pub subcategory_slug: Option<String>,
    #[serde(rename = "listingType")]
    pub listing_type: String,
    #[serde(rename = "brandSlug")]
    pub brand_slug: Option<String>,
    #[serde(rename = "model")]
    pub model: Option<String>,
    #[serde(rename = "sellerId")]
    pub seller_id: String,
    #[serde(rename = "sellerTrustScore")]
    pub seller_trust_score: i32,
    #[serde(rename = "rankScore", serialize_with = "number")]
    pub rank_score: f64,
    #[serde(rename = "rankTrustComponent", serialize_with = "maybe_number")]
    pub rank_trust_component: Option<f64>,
    #[serde(rename = "rankDemandComponent", serialize_with = "maybe_number")]
    pub rank_demand_component: Option<f64>,
    #[serde(rename = "rankRecencyComponent", serialize_with = "maybe_number")]
    pub rank_recency_component: Option<f64>,
    #[serde(rename = "rankFormulaVersion")]
    pub rank_formula_version: Option<String>,
    #[serde(rename = "rankComputedAt")]
    pub rank_computed_at: Option<DbTime>,
    #[serde(rename = "complianceStatus")]
    pub compliance_status: String,
    #[serde(rename = "takenDownAt")]
    pub taken_down_at: Option<DbTime>,
    #[serde(rename = "takedownOrderId")]
    pub takedown_order_id: Option<String>,
    #[serde(rename = "externalId")]
    pub external_id: Option<String>,
    #[serde(rename = "buildingKey")]
    pub building_key: Option<String>,
    #[serde(rename = "verified")]
    pub verified: bool,
    #[serde(rename = "identityHold")]
    pub identity_hold: bool,
    #[serde(rename = "identityMarkNotice")]
    pub identity_mark_notice: Option<String>,
    #[serde(rename = "verificationMethod")]
    pub verification_method: Option<String>,
    #[serde(rename = "verifiedAt")]
    pub verified_at: Option<DbTime>,
    #[serde(rename = "verifiedBy")]
    pub verified_by: Option<String>,
    #[serde(rename = "verificationNotes")]
    pub verification_notes: Option<String>,
    #[serde(rename = "searchText")]
    pub search_text: String,
    #[serde(rename = "facetTokens")]
    pub facet_tokens: Option<String>,
    #[serde(rename = "status")]
    pub status: String,
    #[serde(rename = "marketPosition")]
    pub market_position: Option<String>,
    #[serde(rename = "availabilityConfirmedAt")]
    pub availability_confirmed_at: Option<DbTime>,
    #[serde(rename = "soldChannel")]
    pub sold_channel: Option<String>,
    #[serde(rename = "soldToProfileId")]
    pub sold_to_profile_id: Option<Uuid>,
    #[serde(rename = "soldPlatform")]
    pub sold_platform: Option<String>,
    #[serde(rename = "soldAt")]
    pub sold_at: Option<DbTime>,
    #[serde(rename = "salePrice", serialize_with = "maybe_number")]
    pub sale_price: Option<f64>,
    #[serde(rename = "saleConfirmedAt")]
    pub sale_confirmed_at: Option<DbTime>,
    #[serde(rename = "saleDeclinedAt")]
    pub sale_declined_at: Option<DbTime>,
    #[serde(rename = "saleBuyerHistory")]
    pub sale_buyer_history: Option<String>,
    #[serde(rename = "saleConfirmPromptedAt")]
    pub sale_confirm_prompted_at: Option<DbTime>,
    #[serde(rename = "postedAt")]
    pub posted_at: DbTime,
    #[serde(rename = "views")]
    pub views: i32,
    #[serde(rename = "savedCount")]
    pub saved_count: i32,
    #[serde(rename = "featured")]
    pub featured: bool,
    #[serde(rename = "attributes")]
    pub attributes: Option<String>,
    #[serde(rename = "year")]
    pub year: Option<i32>,
    #[serde(rename = "mileageKm")]
    pub mileage_km: Option<i32>,
    #[serde(rename = "engineL", serialize_with = "maybe_number")]
    pub engine_l: Option<f64>,
    #[serde(rename = "engineCc")]
    pub engine_cc: Option<i32>,
    #[serde(rename = "areaM2", serialize_with = "maybe_number")]
    pub area_m2: Option<f64>,
    #[serde(rename = "salaryM")]
    pub salary_m: Option<i32>,
    #[serde(rename = "contactCount")]
    pub contact_count: i32,
    #[serde(rename = "createdAt")]
    pub created_at: DbTime,
    #[serde(rename = "updatedAt")]
    pub updated_at: DbTime,
    #[serde(rename = "category.id")]
    pub kind_id: String,
    #[serde(rename = "category.name")]
    pub kind_name: String,
    #[serde(rename = "category.nameVi")]
    pub kind_name_vi: String,
    #[serde(rename = "category.slug")]
    pub kind_slug: String,
    #[serde(rename = "category.icon")]
    pub kind_icon: String,
    #[serde(rename = "category.color")]
    pub kind_color: String,
    #[serde(rename = "category.description")]
    pub kind_description: Option<String>,
    #[serde(rename = "seller.id")]
    pub shop_id: String,
    #[serde(rename = "seller.ownerId")]
    pub shop_owner_id: Option<Uuid>,
    #[serde(rename = "seller.claimedAt")]
    pub shop_claimed_at: Option<DbTime>,
    #[serde(rename = "seller.avatarUrl")]
    pub shop_avatar_url: Option<String>,
    #[serde(rename = "seller.name")]
    pub shop_name: String,
    #[serde(rename = "seller.avatarColor")]
    pub shop_avatar_color: String,
    #[serde(rename = "seller.rating", serialize_with = "number")]
    pub shop_rating: f64,
    #[serde(rename = "seller.reviewCount")]
    pub shop_review_count: i32,
    #[serde(rename = "seller.verified")]
    pub shop_verified: bool,
    #[serde(rename = "seller.verifiedSeller")]
    pub shop_verified_seller: bool,
    #[serde(rename = "seller.officialPartner")]
    pub shop_official_partner: bool,
    #[serde(rename = "seller.bannerUrl")]
    pub shop_banner_url: Option<String>,
    #[serde(rename = "seller.bannerMobileUrl")]
    pub shop_banner_mobile_url: Option<String>,
    #[serde(rename = "seller.affiliateDiscountCode")]
    pub shop_affiliate_discount_code: Option<String>,
    #[serde(rename = "seller.affiliateDiscountPercent")]
    pub shop_affiliate_discount_percent: Option<i32>,
    #[serde(rename = "seller.trustScore")]
    pub shop_trust_score: i32,
    #[serde(rename = "seller.trustTier")]
    pub shop_trust_tier: String,
    #[serde(rename = "seller.memberSince")]
    pub shop_member_since: DbTime,
    #[serde(rename = "seller.responseRate")]
    pub shop_response_rate: i32,
    #[serde(rename = "seller.responseTime")]
    pub shop_response_time: String,
    #[serde(rename = "seller.responseMetricAt")]
    pub shop_response_metric_at: Option<DbTime>,
    #[serde(rename = "seller.location")]
    pub shop_location: Option<String>,
    #[serde(rename = "seller.bio")]
    pub shop_bio: Option<String>,
    #[serde(rename = "seller.phone")]
    pub shop_phone: Option<String>,
    #[serde(rename = "seller.legalName")]
    pub shop_legal_name: Option<String>,
    #[serde(rename = "seller.legalAddress")]
    pub shop_legal_address: Option<String>,
    #[serde(rename = "seller.idNumber")]
    pub shop_id_number: Option<String>,
    #[serde(rename = "seller.taxCode")]
    pub shop_tax_code: Option<String>,
    #[serde(rename = "seller.identityUpdatedAt")]
    pub shop_identity_updated_at: Option<DbTime>,
    #[serde(rename = "seller.taxCheckedAt")]
    pub shop_tax_checked_at: Option<DbTime>,
    #[serde(rename = "seller.taxRegisteredName")]
    pub shop_tax_registered_name: Option<String>,
    #[serde(rename = "seller.taxActive")]
    pub shop_tax_active: Option<bool>,
    #[serde(rename = "seller.verifiedIdentityHash")]
    pub shop_verified_identity_hash: Option<String>,
    #[serde(rename = "seller.verifiedAt")]
    pub shop_verified_at: Option<DbTime>,
    #[serde(rename = "seller.verifiedUntil")]
    pub shop_verified_until: Option<DbTime>,
    #[serde(rename = "seller.verifiedBy")]
    pub shop_verified_by: Option<String>,
    #[serde(rename = "seller.owner.accountType")]
    pub owner_account_type: Option<String>,
    #[serde(rename = "seller.owner.lastSeenAt")]
    pub owner_last_seen_at: Option<DbTime>,
    #[serde(rename = "seller.owner.avatarUrl")]
    pub owner_avatar_url: Option<String>,
    #[serde(rename = "seller.handle.handle")]
    pub handle: Option<String>,
}

#[derive(Serialize)]
pub struct Card {
    #[serde(rename = "sellerId")]
    pub seller_id: String,
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "title")]
    pub title: String,
    #[serde(rename = "titleVi")]
    pub title_vi: Option<String>,
    #[serde(rename = "price", serialize_with = "number")]
    pub price: f64,
    #[serde(rename = "priceUnit")]
    pub price_unit: String,
    #[serde(rename = "currency")]
    pub currency: String,
    #[serde(rename = "negotiable")]
    pub negotiable: bool,
    #[serde(rename = "previousPrice", serialize_with = "maybe_number")]
    pub previous_price: Option<f64>,
    #[serde(rename = "priceDropAt")]
    pub price_drop_at: Option<DbTime>,
    #[serde(rename = "urgentUntil")]
    pub urgent_until: Option<DbTime>,
    #[serde(rename = "location")]
    pub location: String,
    #[serde(rename = "district")]
    pub district: Option<String>,
    #[serde(rename = "city")]
    pub city: String,
    #[serde(rename = "lat", serialize_with = "maybe_number")]
    pub lat: Option<f64>,
    #[serde(rename = "lng", serialize_with = "maybe_number")]
    pub lng: Option<f64>,
    #[serde(rename = "images")]
    pub images: String,
    #[serde(rename = "video")]
    pub video: Option<String>,
    #[serde(rename = "buildingKey")]
    pub building_key: Option<String>,
    #[serde(rename = "subcategorySlug")]
    pub subcategory_slug: Option<String>,
    #[serde(rename = "brandSlug")]
    pub brand_slug: Option<String>,
    #[serde(rename = "model")]
    pub model: Option<String>,
    #[serde(rename = "condition")]
    pub condition: Option<String>,
    #[serde(rename = "marketPosition")]
    pub market_position: Option<String>,
    #[serde(rename = "verified")]
    pub verified: bool,
    #[serde(rename = "postedAt")]
    pub posted_at: DbTime,
    #[serde(rename = "savedCount")]
    pub saved_count: i32,
    #[serde(rename = "contactCount")]
    pub contact_count: i32,
    #[serde(rename = "createdAt")]
    pub created_at: DbTime,
    #[serde(rename = "affiliateUrl")]
    pub affiliate_url: Option<String>,
    #[serde(rename = "listingType")]
    pub listing_type: String,
    #[serde(rename = "attributes")]
    pub attributes: Option<String>,
    #[serde(rename = "identityMarkNotice")]
    pub identity_mark_notice: Option<String>,
    #[serde(rename = "facetTokens")]
    pub facet_tokens: Option<String>,
    #[serde(rename = "areaM2", serialize_with = "maybe_number")]
    pub area_m2: Option<f64>,
    #[serde(rename = "category.id")]
    pub kind_id: String,
    #[serde(rename = "category.name")]
    pub kind_name: String,
    #[serde(rename = "category.nameVi")]
    pub kind_name_vi: String,
    #[serde(rename = "category.slug")]
    pub kind_slug: String,
    #[serde(rename = "category.icon")]
    pub kind_icon: String,
    #[serde(rename = "category.color")]
    pub kind_color: String,
    #[serde(rename = "seller.trustScore")]
    pub shop_trust_score: i32,
    #[serde(rename = "seller.officialPartner")]
    pub shop_official_partner: bool,
    #[serde(rename = "seller.ownerId")]
    pub shop_owner_id: Option<Uuid>,
    #[serde(rename = "seller.owner.accountType")]
    pub owner_account_type: Option<String>,
}
