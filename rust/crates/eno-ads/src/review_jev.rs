//! `src/lib/ads/review-jev.ts`; unit `shared:lib/ads#4`, note `shared-lib_ads-4.md`.

use crate::review_reasons::ReviewReasonCode;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdQuestionKey {}

#[derive(Clone, Debug)]
pub struct JevScores(pub [f64; 32]);

#[derive(Clone, Debug)]
pub struct AdWords<'a> {
    pub advertiser_name: &'a str,
    pub legal_name: &'a str,
    pub headline: &'a str,
    pub body: Option<&'a str>,
    pub permit_ref: Option<&'a str>,
    pub landing_host: &'a str,
    pub landing_final_host: Option<&'a str>,
    pub landing_title: Option<&'a str>,
    pub landing_description: Option<&'a str>,
}

pub fn ad_review_key(gemini_model: &str) -> String {
    todo!()
}

pub fn is_provisional_review(m: &str) -> bool {
    todo!()
}

pub fn review_counts_here(m: &str, allow_provisional: bool) -> bool {
    todo!()
}

pub fn jev_ad_questions() -> Value {
    todo!()
}

pub fn jev_ad_state(w: &AdWords<'_>) -> String {
    todo!()
}

pub fn read_jev_answers(v: Option<&Value>) -> Option<JevScores> {
    todo!()
}

pub fn jev_ad_verdict(s: &JevScores) -> (Vec<ReviewReasonCode>, Vec<AdQuestionKey>) {
    todo!()
}

#[derive(Clone, Debug)]
pub struct OfferUrls {}
