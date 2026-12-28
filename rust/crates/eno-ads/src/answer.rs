//! `src/lib/ads/answer.ts`; unit `shared:lib/ads#1`, note `shared-lib_ads-1.md`.
//!
//! Others also import `PENDING_MESSAGE`.

use crate::book::AdRow;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct AdView {}

pub fn ad_view(ad: &AdRow) -> AdView {
    todo!()
}

#[derive(Clone, Debug, PartialEq)]
pub enum PaymentRefusal<'a> {
    Invalid(&'a str),
    Failed(&'a str),
}

pub fn book_failure_message(r: PaymentRefusal<'_>) -> String {
    todo!()
}
