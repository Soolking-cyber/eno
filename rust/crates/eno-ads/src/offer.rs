//! `src/lib/ads/offer.ts`; unit `shared:lib/ads#4`, note `shared-lib_ads-4.md`.
//!
//! Others also import `AD_POLICY_URL`.

use eno_core::cx::Cx;

use crate::review_jev::OfferUrls;
use crate::x402_config::X402Config;
use crate::x402_wire::PaymentRequired;
use eno_db::DbTime;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct OfferError {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdOffer {
    pub available: bool,
    pub price: Option<Value>,
    pub prices: Vec<Value>,
    pub min_hours: f64,
    pub max_hours: f64,
    pub price_vnd_reference: f64,
    pub duration_days: f64,
    pub placements: Vec<Value>,
    pub label: String,
    pub requires: String,
    pub how_to_buy: Value,
    pub creative_ads: Value,
    pub bank_transfer: Value,
    pub audience: Value,
}

/// Where the payment request is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Http,
    Mcp,
}

/// What is paid for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdKind {
    Listing,
    Creative,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Banned,
    Claim,
    Permit,
}

pub fn ad_payment_required(
    urls: &OfferUrls,
    cfg: &X402Config,
    t: Transport,
    error: Option<&str>,
    hours: u32,
    kind: AdKind,
) -> PaymentRequired {
    todo!()
}

pub async fn ad_offer(
    cx: &Cx,
    cfg: Option<&X402Config>,
    now: DbTime,
) -> Result<AdOffer, OfferError> {
    todo!()
}

pub const HEADER_CREATIVE_ID: &str = "Eno-Ad-Creative-Id";
