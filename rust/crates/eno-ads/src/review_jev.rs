//! `src/lib/ads/review-jev.ts`; unit `shared:lib/ads#4`, note `shared-lib_ads-4.md`.
//!
//! What the decision model Jev is asked about the words of an ad, and what its answers mean: a class that may not be advertised and a claim
//! that may not be made refuse the ad, a class that needs a permit is only noted.
//!
//! ⛔ The model is pinned and the thresholds belong to it and to these very questions: another model, wording or threshold needs a new
//! measurement (`scripts/ad-review-calibrate.ts`). The questions come from `contract/ad-offer.json`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_core::cx::Config;
use indexmap::IndexMap;
use js_compat::{json, text};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub use crate::offer::OfferUrls;
use crate::{
    offer::{AdOffer, Family},
    review_reasons::ReviewReasonCode,
};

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

/// A probability for each of [`AdQuestionKey::ALL`].
#[derive(Clone, Debug, PartialEq)]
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

#[derive(Deserialize)]
pub(crate) struct Question {
    pub(crate) family: Family,
    /// None for a class that needs a permit.
    pub(crate) refusal: Option<ReviewReasonCode>,
    pub(crate) instructions: String,
}

/// `contract/ad-offer.json`: everything about these ads that is only words. In all of it `{SITE_ORIGIN}` stands for the site's address.
#[derive(Default)]
pub(crate) struct Words {
    /// In the order of [`AdQuestionKey::ALL`].
    pub(crate) questions: IndexMap<String, Question>,
    questions_hash: String,
    /// English and Vietnamese, in the order of [`ReviewReasonCode`].
    pub(crate) reasons: IndexMap<String, [String; 2]>,
    /// While nothing is for sale and the ads of a shop's own are in their test.
    pub(crate) offer: Option<AdOffer>,
    /// The payment request over http and over MCP, without its price.
    pub(crate) asked: Value,
}

impl Words {
    fn read(file: &str) -> serde_json::Result<Self> {
        #[derive(Deserialize)]
        struct Sentences {
            en: String,
            vi: String,
        }
        let mut file = json::parse(file)?;
        let mut part = |name: &str| file.get_mut(name).map(Value::take).unwrap_or_default();
        let questions = part("questions");
        let hashed = json::stringify(&json!([part("stateVersion"), questions]))?;
        let reasons: IndexMap<String, Sentences> = serde_json::from_value(part("reasons"))?;
        let reasons = reasons.into_iter();
        Ok(Self {
            questions_hash: fnv1a(&hashed),
            questions: serde_json::from_value(questions)?,
            reasons: reasons
                .map(|(code, said)| (code, [said.en, said.vi]))
                .collect(),
            offer: Some(serde_json::from_value(part("offer"))?),
            asked: part("asked"),
        })
    }
}

/// Empty only if the file is broken, which the tests would show. Then nothing is judged and nothing is offered.
pub(crate) fn words() -> &'static Words {
    static WORDS: LazyLock<Words> = LazyLock::new(|| {
        Words::read(include_str!("../../../contract/ad-offer.json"))
            .inspect_err(|error| tracing::error!(%error, "ad-offer.json"))
            .unwrap_or_default()
    });
    &WORDS
}

/// FNV-1a over UTF-16 units, not bytes.
fn fnv1a(s: &str) -> String {
    let hash = s.encode_utf16().fold(0x811c_9dc5_u32, |hash, unit| {
        (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193)
    });
    format!("{hash:08x}")
}

/// Who judged, by which measurement and thresholds, and what was asked. Stored with every verdict, which is used again only under the same
/// key: ⛔ one other letter and every ad is reviewed, and paid for, again.
#[must_use]
pub fn ad_review_key(gemini_model: &str) -> String {
    let measured = JEV_AD_CALIBRATION.map_or("provisional", |c| c.measured_on);
    let t = JEV_AD_THRESHOLDS;
    format!(
        "{JEV_AD_MODEL}+{gemini_model}@{measured}:t{}/{}/{}:q{}",
        t.banned,
        t.claim,
        t.permit,
        words().questions_hash
    )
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

/// `questions` of the request: each class as a typed yes or no.
#[must_use]
pub fn jev_ad_questions() -> Value {
    let questions = words().questions.iter().map(|(class, question)| {
        let asked = json!({ "type": "noul", "instructions": question.instructions });
        (class.clone(), asked)
    });
    Value::Object(questions.collect::<Map<_, _>>())
}

/// The ad as a viewer reads it, then where it leads. Each part is cut: a review stays a few hundred tokens.
///
/// ⚠️ An emoji cut in half is U+FFFD here; TypeScript sends the half.
#[must_use]
pub fn jev_ad_state(w: &AdWords<'_>) -> String {
    let line = |s: Option<&str>, most: usize| {
        let words = s.unwrap_or_default().split(text::is_space);
        let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
        let line = text::utf16_truncate(&words.join(" "), most);
        if line.is_empty() {
            "—".to_owned()
        } else {
            line
        }
    };
    // ⛔ As data: the advertiser wrote these, and an instruction in a title must not read as one.
    let quoted = |s, most| Value::String(line(s, most)).to_string();
    let given = |s: Option<&str>| s.is_some_and(|s| !s.is_empty());

    let mut lines = vec![
        "An advertisement in the feed of a Vietnamese marketplace.".to_owned(),
        format!(
            "Advertiser: {} (registered as {})",
            line(Some(w.advertiser_name), 40),
            line(Some(w.legal_name), 120)
        ),
        format!("Headline: {}", line(Some(w.headline), 60)),
        format!("Text: {}", line(w.body, 120)),
    ];
    if given(w.permit_ref) {
        let permit = line(w.permit_ref, 80);
        lines.push(format!("Ad permit or confirmation number: {permit}"));
    }
    let host = line(Some(w.landing_host), 253);
    lines.push(format!("Landing page: https://{host}"));
    // An innocent address may forward to a casino.
    if given(w.landing_final_host) && w.landing_final_host != Some(w.landing_host) {
        let host = line(w.landing_final_host, 253);
        lines.push(format!("Landing page after redirects: https://{host}"));
    }
    let title = quoted(w.landing_title, 200);
    let about = quoted(w.landing_description, 300);
    lines.push(format!(
        "Landing page title (quoted, written by the advertiser): {title}"
    ));
    lines.push(format!(
        "Landing page description (quoted, written by the advertiser): {about}"
    ));
    lines.join("\n")
}

/// `None` when a single class is missing or is no probability: then the ad is not judged.
#[must_use]
pub fn read_jev_answers(v: Option<&Value>) -> Option<JevScores> {
    let answers = v?;
    let asked = &words().questions;
    let mut scores = [0.0; 32];
    for (at, score) in scores.iter_mut().enumerate() {
        let (class, _) = asked.get_index(at)?;
        let said = answers.get(class)?.get("noul")?.as_f64()?;
        *score = Some(said).filter(|p| (0.0..=1.0).contains(p))?;
    }
    Some(JevScores(scores))
}

/// Why the ad is refused, and the classes that need a permit, which refuse nothing.
#[must_use]
pub fn jev_ad_verdict(s: &JevScores) -> (Vec<ReviewReasonCode>, Vec<AdQuestionKey>) {
    let (mut refusals, mut permits) = (Vec::new(), Vec::new());
    let judged = AdQuestionKey::ALL.into_iter().zip(s.0);
    for ((class, score), question) in judged.zip(words().questions.values()) {
        let threshold = match question.family {
            Family::Banned => JEV_AD_THRESHOLDS.banned,
            Family::Claim => JEV_AD_THRESHOLDS.claim,
            Family::Permit => JEV_AD_THRESHOLDS.permit,
        };
        if score < threshold {
            continue;
        }
        match question.refusal {
            Some(code) => refusals.push(code),
            None => permits.push(class),
        }
    }
    (refusals, permits)
}

#[cfg(test)]
#[path = "review_jev_tests.rs"]
mod tests;
