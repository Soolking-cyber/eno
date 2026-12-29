//! `src/lib/ads/review-reasons.ts`; unit `shared:lib/ads#4`, note `shared-lib_ads-4.md`.
//!
//! Why an ad was refused: a code that clients branch on, never renamed, and a sentence in English and in Vietnamese. The sentences come from
//! `contract/ad-offer.json`. A class that needs a permit is no reason.
#![warn(unused, clippy::all, clippy::todo)]

use serde::{Deserialize, Serialize};

use crate::review_jev::words;

/// Written and read by serde as the stored code: `legal_name_invalid`. In the order of `REVIEW_REASONS`, which [`review_reason`] counts on.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ReviewReason {
    pub code: &'static str,
    pub en: &'static str,
    pub vi: &'static str,
}

#[must_use]
pub fn review_reason(code: ReviewReasonCode) -> ReviewReason {
    // Always there: the test below compares both lists.
    let written = words().reasons.get_index(code as usize);
    let (code, en, vi) = written.map_or(("", "", ""), |(code, [en, vi])| (code, en, vi));
    ReviewReason { code, en, vi }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_code_has_its_own_sentences() {
        let exported = js_compat::json::parse(include_str!("../../../contract/ad-offer.json"));
        let exported = exported.unwrap()["reasons"].take();
        let exported = exported.as_object().unwrap();
        assert_eq!(
            exported.len(),
            ReviewReasonCode::CreativeRemoved as usize + 1
        );
        for (at, (name, said)) in exported.iter().enumerate() {
            let code: ReviewReasonCode = serde_json::from_value(json!(name)).unwrap();
            assert_eq!(code as usize, at);
            assert_eq!(json!(code), *name);
            let reason = review_reason(code);
            assert_eq!(
                json!(reason),
                json!({ "code": name, "en": said["en"], "vi": said["vi"] })
            );
        }
        // `isReviewReasonCode`
        for other in [
            json!("constructor"),
            json!(""),
            json!("Banned_tobacco"),
            json!(5),
            json!(null),
        ] {
            assert!(serde_json::from_value::<ReviewReasonCode>(other).is_err());
        }
    }
}
