//! `src/lib/ads/review-jev.ts`; unit `shared:lib/ads#4`, note `shared-lib_ads-4.md`.

use crate::review_reasons::ReviewReasonCode;
use eno_core::cx::Config;
use serde::Serialize;
use serde_json::Value;

pub const JEV_AD_MODEL: &str = "jev-1.14.0";

#[derive(Clone, Copy, Debug, Serialize)]
pub struct JevThresholds {
    pub banned: f64,
    pub claim: f64,
    pub permit: f64,
}

pub const JEV_AD_THRESHOLDS: JevThresholds = JevThresholds {
    banned: 0.5,
    claim: 0.6,
    permit: 0.5,
};

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JevCalibration {
    pub measured_on: &'static str,
    pub model: &'static str,
    pub samples: u32,
}

/// `None` sells nothing.
pub const JEV_AD_CALIBRATION: Option<JevCalibration> = Some(JevCalibration {
    measured_on: "2026-11-25",
    model: JEV_AD_MODEL,
    samples: 36,
});

/// Written by serde as the class is stored: `infant_formula`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AdQuestionKey {
    Tobacco,
    Alcohol,
    InfantFormula,
    PrescriptionDrugs,
    Weapons,
    Fireworks,
    Gambling,
    Sexual,
    Drugs,
    Counterfeit,
    Wildlife,
    Mlm,
    DebtCollection,
    SpyDevices,
    VisaLegal,
    Unlawful,
    Superlative,
    Comparison,
    NationalSymbols,
    Map,
    Misleading,
    Medicine,
    Cosmetics,
    Supplements,
    Medical,
    Finance,
    RealEstateProject,
    StudyWorkAbroad,
    Pesticides,
    Veterinary,
    Fertiliser,
    HouseholdInsecticide,
}

impl AdQuestionKey {
    /// In the order of the questions, which is the order of [`JevScores`].
    pub const ALL: [Self; 32] = [
        Self::Tobacco,
        Self::Alcohol,
        Self::InfantFormula,
        Self::PrescriptionDrugs,
        Self::Weapons,
        Self::Fireworks,
        Self::Gambling,
        Self::Sexual,
        Self::Drugs,
        Self::Counterfeit,
        Self::Wildlife,
        Self::Mlm,
        Self::DebtCollection,
        Self::SpyDevices,
        Self::VisaLegal,
        Self::Unlawful,
        Self::Superlative,
        Self::Comparison,
        Self::NationalSymbols,
        Self::Map,
        Self::Misleading,
        Self::Medicine,
        Self::Cosmetics,
        Self::Supplements,
        Self::Medical,
        Self::Finance,
        Self::RealEstateProject,
        Self::StudyWorkAbroad,
        Self::Pesticides,
        Self::Veterinary,
        Self::Fertiliser,
        Self::HouseholdInsecticide,
    ];
}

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

/// Judged before the thresholds were measured.
#[must_use]
pub fn is_provisional_review(m: &str) -> bool {
    m.contains("@provisional")
}

/// May an ad that was reviewed under this key be priced, booked or served here? `allow_provisional`: [`provisional_review_allowed`].
#[must_use]
pub fn review_counts_here(m: &str, allow_provisional: bool) -> bool {
    allow_provisional || !is_provisional_review(m)
}

/// For a preview only. ⚠️ Exactly "1": unlike `ADS_CREATIVE_OPEN` it is not trimmed.
#[must_use]
pub fn provisional_review_allowed(config: &Config) -> bool {
    config.get("AD_REVIEW_ALLOW_PROVISIONAL") == Some("1")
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
