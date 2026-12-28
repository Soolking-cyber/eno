//! `src/lib/ucp/ad-item.ts`; unit `shared:lib/ucp#1`, note `shared-lib_ucp-1.md`.

use eno_ads::bank_periods::BankPeriod;
use eno_core::cx::Cx;
use eno_core::cx::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Vi,
}

pub fn parse_ad_id(id: &str) -> Option<(String, Option<BankPeriod>)> {
    todo!()
}

pub fn ad_variant_id(listing_id: &str, p: BankPeriod) -> String {
    todo!()
}

pub fn ad_title(t: &str, l: Lang) -> String {
    todo!()
}

pub fn period_title(p: BankPeriod, l: Lang) -> String {
    todo!()
}

#[derive(Clone, Debug)]
pub struct AdTarget {
    pub listing_id: String,
    pub title: String,
    pub image: Option<String>,
    pub url: String,
}

pub async fn ad_target(cx: &Cx, listing_id: &str) -> Result<Option<AdTarget>, Error> {
    todo!()
}
