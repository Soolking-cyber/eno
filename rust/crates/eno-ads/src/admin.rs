//! `src/lib/ads/admin.ts`; unit `area:admin-ads#1`, note `area-admin-ads-1.md`.

use crate::book::AdError;
use crate::stats::BadAmount;
use eno_core::cx::Cx;
use eno_db::DbTime;
use serde::Serialize;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Run {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankAction {
    Paid,
    Cancel,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveAnswer {
    pub ok: bool,
    pub already_removed: bool,
    pub refunds: Vec<RemovedAd>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum RemovedAd {
    Vnd {
        #[serde(rename = "adId")]
        ad_id: String,
        paid_vnd: i64,
        unused_vnd: i64,
        settled: bool,
    },
    Usdc {
        #[serde(rename = "adId")]
        ad_id: String,
        paid_usdc: String,
        unused_usdc: String,
        settled: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Removed {
    pub already_removed: bool,
    pub refunds: Vec<RemovedAd>,
}

/// None = no such creative.
pub async fn remove_ad_creative(
    cx: &Cx,
    creative_id: &str,
    admin: &str,
    reason: &str,
    now: DbTime,
) -> Result<Option<Removed>, AdError> {
    todo!()
}

/// Pure, for the tests of section 7.
pub fn refund_of(run: &Run, now_ms: i64) -> Result<RemovedAd, BadAmount> {
    todo!()
}
