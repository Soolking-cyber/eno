//! `src/lib/types.ts`; unit `shared:lib#63`, note `shared-lib-63.md`.

#![warn(unused, clippy::all, clippy::todo)]

use crate::job_pay_label::JobPayLabel;
use indexmap::IndexMap;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CategoryColor {
    #[serde(rename = "brand")]
    Brand,
    #[serde(rename = "sky")]
    Sky,
    #[serde(rename = "indigo")]
    Indigo,
    #[serde(rename = "violet")]
    Violet,
    #[serde(rename = "cyan")]
    Cyan,
    #[serde(rename = "teal")]
    Teal,
}

// The two wire shapes list their fields in the order `serialize.ts` writes them; the keys callers add come last. `Option<Option<_>>` is a
// key that can be absent and can be null.

/// `color` as stored: one of [`CategoryColor`], unchecked, as in TypeScript.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListingCategory {
    pub id: String,
    pub name: String,
    pub name_vi: String,
    pub slug: String,
    pub icon: String,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardSeller {
    pub trust_score: i32,
    pub is_business: bool,
    pub official_partner: bool,
    pub unrated: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedListingCard {
    pub id: String,
    pub seller_id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub price: f64,
    pub price_unit: String,
    pub is_partner_booking: bool,
    pub is_sponsored: bool,
    pub listing_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_type: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_employer: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_pay: Option<JobPayLabel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity_mark: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_proof: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_subjects: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_focus_y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home_facts: Option<Value>,
    pub currency: String,
    pub negotiable: bool,
    pub prev_price: Option<f64>,
    pub urgent: bool,
    pub urgent_until: Option<String>,
    pub location: String,
    pub district: Option<String>,
    pub city: String,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub building_key: Option<String>,
    pub subcategory_slug: Option<String>,
    /// What is stored, also an element that is not text.
    pub images: Vec<Value>,
    pub video: Option<String>,
    pub brand_slug: Option<String>,
    pub model: Option<String>,
    pub condition: Option<String>,
    pub good_price: bool,
    pub verified: bool,
    pub posted_at: String,
    pub is_new: bool,
    pub saved_count: i32,
    pub contact_count: i32,
    pub category: ListingCategory,
    pub seller: CardSeller,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub match_class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "titleI18n")]
    pub title_i18n: Option<IndexMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ad_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListingSeller {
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
    pub member_since: String,
    /// Always null: a list must not give phone numbers away.
    pub phone: Option<String>,
    pub is_business: bool,
    pub unrated: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SerializedListing {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub description_vi: Option<String>,
    pub description: String,
    pub price: f64,
    pub price_unit: String,
    pub is_partner_booking: bool,
    pub is_sponsored: bool,
    pub currency: String,
    pub negotiable: bool,
    pub affiliate_url: Option<String>,
    pub affiliate_discount_code: Option<String>,
    pub affiliate_discount_percent: Option<i32>,
    pub prev_price: Option<f64>,
    pub price_drop_at: Option<String>,
    pub drop_expires_at: Option<String>,
    pub urgent: bool,
    pub urgent_until: Option<String>,
    pub location: String,
    pub district: Option<String>,
    pub city: String,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub condition: Option<String>,
    pub images: Vec<Value>,
    pub video: Option<String>,
    pub category_id: String,
    pub subcategory_slug: Option<String>,
    pub brand_slug: Option<String>,
    pub model: Option<String>,
    pub listing_type: String,
    pub category: ListingCategory,
    pub seller_id: String,
    pub seller: ListingSeller,
    pub verified: bool,
    pub status: String,
    pub verification_method: Option<String>,
    pub verified_at: Option<String>,
    pub verified_by: Option<String>,
    pub verification_notes: Option<String>,
    pub posted_at: String,
    pub is_new: bool,
    pub views: i32,
    pub saved_count: i32,
    pub contact_count: i32,
    pub availability_confirmed_at: Option<String>,
    pub featured: bool,
    pub attributes: Value,
    pub year: Option<i32>,
    pub mileage_km: Option<i32>,
    pub engine_l: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "titleI18n")]
    pub title_i18n: Option<IndexMap<String, String>>,
}

pub const NEW_LISTING_MS: i64 = 86_400_000;
