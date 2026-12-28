//! `src/lib/haga-partner.ts`; unit `area:cron-haga-sync#1`, note `area-cron-haga-sync-1.md`.
//!
//! Others also import `SERVICE_GROUPS`.

use crate::haga_read::HagaPage;
use eno_base::guides_registry::Lang;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Kind {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HagaSeller {
    pub id: String,
    pub owner_id: Option<String>,
    pub owner_email: Option<String>,
    pub official_partner: bool,
    pub trust_score: f64,
}

#[derive(Clone, Debug)]
pub struct HagaServicePart {
    pub part: f64,
    pub of: f64,
    pub key: String,
    pub title: Value,
    pub items: Vec<ServiceItem>,
    pub plan: HagaPlan,
}

/// `SERVICE_GROUPS`, in its order: a title is `{"en":..,"vi":..}`.
pub fn service_groups() -> &'static [HagaServiceGroup] {
    todo!()
}

pub const HAGA_HANDLE: &str = "hagasmartech";
pub const HAGA_NAME: &str = "HAGA Smartech";
pub const HAGA_SITE: &str = "https://hagasmartech.com";
/// `HAGA.read.en`
pub const HAGA_IMPORT_DAY_EN: &str = "25 November 2026";

#[derive(Clone, Debug)]
pub struct HagaServiceGroup {
    pub key: String,
    pub device: Value,
    pub kinds: Vec<Kind>,
    pub title: Value,
    pub intro: Value,
}

#[derive(Clone, Debug)]
pub struct ServiceItem {
    pub record: HagaRecord,
    pub title_en: String,
    pub title_vi: String,
    pub price: f64,
    pub terms_en: Option<String>,
    pub terms_vi: Option<String>,
}

pub type ServiceGroup = HagaServiceGroup;

#[derive(Clone, Debug)]
pub struct HagaRead {
    pub en: String,
    pub vi: String,
}

pub fn haga_read_on(at_ms: f64) -> HagaRead {
    todo!()
}

pub fn default_read() -> HagaRead {
    todo!()
}

#[derive(Clone, Debug)]
pub struct HagaRecord {
    pub slug: String,
    pub url: String,
    /// `'used'` or `'service'`
    pub kind: &'static str,
    pub list_name: String,
    pub list_prices: Vec<f64>,
    pub vi: Option<HagaPage>,
    pub en: Option<HagaPage>,
}

#[derive(Clone, Debug)]
pub struct HagaRow {
    pub external_id: String,
    pub title: String,
    pub title_vi: String,
    pub description: String,
    pub description_vi: String,
    pub price: f64,
    pub price_unit: String,
    pub currency: String,
    pub negotiable: bool,
    pub listing_type: String,
    pub condition: Option<String>,
    pub category_slug: String,
    pub subcategory_slug: String,
    pub city: String,
    pub district: String,
    pub location: String,
    pub search_text: String,
}

#[derive(Clone, Debug)]
pub struct HagaPlan {
    pub row: HagaRow,
    pub images: Vec<String>,
    pub source_url: String,
}

#[derive(Clone, Debug)]
pub struct Refusal {
    pub reason: &'static str,
    pub detail: String,
}

pub fn map_haga_used(r: &HagaRecord, read: &HagaRead) -> Result<HagaPlan, Refusal> {
    todo!()
}

pub fn haga_used_price_block(price: f64, read: &HagaRead, lang: Lang) -> String {
    todo!()
}

pub fn group_haga_services(
    rs: &[HagaRecord],
) -> (
    Vec<(&'static ServiceGroup, Vec<ServiceItem>)>,
    Vec<(String, String)>,
) {
    todo!()
}

pub fn map_haga_service_group(
    g: &ServiceGroup,
    items: &[ServiceItem],
    read: &HagaRead,
) -> Result<HagaPlan, Refusal> {
    todo!()
}

pub fn map_haga_service_parts(
    group: &HagaServiceGroup,
    items: &[ServiceItem],
    read: &HagaRead,
    min_parts: f64,
) -> Result<Vec<HagaServicePart>, Refusal> {
    todo!()
}

pub fn haga_seller_refusal(s: Option<&HagaSeller>) -> Option<String> {
    todo!()
}

pub const HAGA_EXTERNAL_PREFIX: &str = "hagasmartech:";
