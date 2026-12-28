//! `src/lib/ads/review-reasons.ts`; unit `shared:lib/ads#4`, note `shared-lib_ads-4.md`.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewReasonCode {}

#[derive(Clone, Debug, Serialize)]
pub struct ReviewReason {
    pub code: &'static str,
    pub en: &'static str,
    pub vi: &'static str,
}

pub fn review_reason(code: ReviewReasonCode) -> ReviewReason {
    todo!()
}
