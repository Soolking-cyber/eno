//! `src/lib/fb-import/shared.ts`; unit `shared:lib/fb-import#1`, note `shared-lib_fb-import-1.md`.

use serde_json::Value;

pub const FB_IMPORT_MAX_ITEMS: usize = 100;

/// The note gives no type for `fb_item_id`, `description`, `location`.
#[derive(Clone, Debug)]
pub struct ReportedItem {
    pub fb_item_id: String,
    pub title: String,
    pub description: Option<String>,
    pub price_amount: Option<String>,
    pub currency: Option<String>,
    pub location: Option<String>,
    pub condition: Option<String>,
    pub photos: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkerReport {
    /// The note gives no type for `job_id`, `lease_id`, `items`.
    Items {
        job_id: String,
        lease_id: String,
        items: String,
    },
    Finished {},
    NotFound {},
    Unavailable {},
    Error {},
}

pub fn parse_worker_report(value: &Value) -> Option<WorkerReport> {
    todo!()
}

pub fn is_facebook_photo_url(value: &str) -> bool {
    todo!()
}

pub fn vnd_from_facebook(value: Option<&str>, value_b: Option<&str>) -> Option<i64> {
    todo!()
}

pub fn price_from_unit(
    amount: Option<&str>,
    currency: Option<&str>,
    unit: Option<&str>,
) -> Option<i64> {
    todo!()
}
