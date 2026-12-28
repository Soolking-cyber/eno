//! `src/lib/core/bulk.ts`; unit `shared:lib/core#1`, note `shared-lib_core-1.md`.

use eno_base::publish_guard::IdentityBlockCode;
use eno_core::cx::Cx;
use eno_core::cx::Error;
use eno_trust::compliance_seller_publish_gate::Decision;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

pub const BULK_MAX_ROWS: usize = 200;

pub const REHOST_IMAGES_PER_HOUR: i32 = 2000;

#[derive(Clone, Debug)]
pub struct BulkSeller {
    pub id: String,
    pub owner_id: Option<Uuid>,
    pub trust_tier: String,
    pub trust_score: i32,
}

#[derive(Clone, Debug)]
pub struct BulkRow(pub Value);

#[derive(Clone, Debug, Serialize)]
pub struct BulkRowResult {
    pub row: usize,
    pub id: Option<String>,
    pub external_id: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct BulkOutcome {
    pub created: usize,
    pub failed: usize,
    pub results: Vec<BulkRowResult>,
    pub image_budget_reached: bool,
    pub blocked: Option<IdentityBlockCode>,
}

pub async fn bulk_import_core(
    cx: &Cx,
    s: &BulkSeller,
    rows: &[BulkRow],
    decision: Option<Decision>,
) -> Result<BulkOutcome, Error> {
    todo!()
}

pub async fn rehost_listing_image(cx: &Cx, url: &str, seller: Option<&str>) -> Option<String> {
    todo!()
}

pub async fn claim_rehosted_images(cx: &Cx, fresh: &[String]) {
    todo!()
}

pub async fn discard_rehosted_images(cx: &Cx, fresh: &[String]) {
    todo!()
}
