//! `src/lib/ads/creative-review.ts`; unit `shared:lib/ads#3`, note `shared-lib_ads-3.md`.
//!
//! Others also import `AD_FIELD_LIMITS`, `AD_IMAGE_MAX_BYTES`.

use crate::review_reasons::ReviewReason;
use crate::review_reasons::ReviewReasonCode;
use eno_core::cx::Cx;
use eno_db::DbError;
use eno_db::DbTime;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ReviewStatus {}

#[derive(Clone, Debug)]
pub struct CreativeFields {
    pub legal_name: String,
    pub tax_code: String,
    pub advertiser_name: String,
    pub headline: String,
    pub body: Option<String>,
    pub permit_ref: Option<String>,
    pub image_url: String,
    pub click_url: String,
}

pub fn parse_creative(raw: &Value) -> Result<(CreativeFields, String), Vec<ReviewReasonCode>> {
    todo!()
}

pub fn creative_hash(f: &CreativeFields) -> String {
    todo!()
}

#[derive(Clone, Debug)]
pub struct CreativeRow {}

#[derive(Clone, Debug)]
pub struct ReviewView {
    pub status: ReviewStatus,
    pub creative_id: Option<String>,
    pub reasons: Vec<ReviewReason>,
    pub permit_classes: Vec<String>,
    pub reused: bool,
    pub reviewed_at: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ReviewOutcome {
    Approved {
        creative: CreativeRow,
        view: ReviewView,
    },
    Refused {
        creative: Option<CreativeRow>,
        view: ReviewView,
    },
    Unavailable(ReviewView),
    Limited(ReviewView),
}

pub async fn review_creative(
    ctx: &Cx,
    seller_id: &str,
    raw: &Value,
    now: DbTime,
) -> Result<ReviewOutcome, DbError> {
    todo!()
}

pub fn stored_reasons(json: &Value) -> Vec<ReviewReason> {
    todo!()
}

pub fn stored_permit_classes(scores: &Value) -> Vec<String> {
    todo!()
}

pub async fn remove_ad_image(ctx: &Cx, url: &str) -> bool {
    todo!()
}

pub const AD_IMAGE_MIN_EDGE: i64 = 600;
