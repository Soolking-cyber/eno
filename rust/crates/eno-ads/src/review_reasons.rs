//! `src/lib/ads/review-reasons.ts`; unit `shared:lib/ads#4`, note `shared-lib_ads-4.md`.

use serde::{Deserialize, Serialize};

/// Written and read by serde as the stored code: `legal_name_invalid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewReasonCode {
    CreativeInvalid,
    LegalNameInvalid,
    TaxCodeInvalid,
    AdvertiserNameInvalid,
    HeadlineInvalid,
    BodyInvalid,
    PermitRefInvalid,
    ImageUrlInvalid,
    ClickUrlInvalid,
    ImageUnreachable,
    ImageTooLarge,
    ImageType,
    ImageTooSmall,
    ImageAspect,
    LandingUnreachable,
    LandingNotPage,
    BannedWord,
    BannedTobacco,
    BannedAlcohol,
    BannedInfantFormula,
    BannedPrescriptionDrugs,
    BannedWeapons,
    BannedFireworks,
    BannedGambling,
    BannedSexual,
    BannedDrugs,
    BannedCounterfeit,
    BannedWildlife,
    BannedMlm,
    BannedDebtCollection,
    BannedSpyDevices,
    BannedVisaLegal,
    BannedUnlawful,
    ClaimSuperlative,
    ClaimComparison,
    ClaimNationalSymbols,
    ClaimMap,
    ClaimMisleading,
    ContentProhibited,
    ReviewUnavailable,
    ReviewLimit,
    CreativeRemoved,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReviewReason {
    pub code: &'static str,
    pub en: &'static str,
    pub vi: &'static str,
}

pub fn review_reason(code: ReviewReasonCode) -> ReviewReason {
    todo!()
}
