//! `src/lib/kyc/service.ts`; unit `area:seller#2`, note `area-seller-2.md`.

use eno_core::cx::Cx;
use eno_core::cx::Error;
use eno_db::DbTime;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentRead {
    pub surname: String,
    pub given_names: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_expiry: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nationality: Option<String>,
    pub nationality_from_mrz: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuing_state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_number: Option<String>,
    pub mrz_valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_disagreement: Option<Value>,
}

/// Its secret must not reach a log.
impl std::fmt::Debug for DocumentRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentRead").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    A,
    B,
}

#[derive(Clone)]
pub struct KycSubmitInput {
    pub challenge_code: String,
    pub tier: Tier,
    pub document_path: String,
    pub selfie_path: String,
    pub mrz_line1: Option<String>,
    pub mrz_line2: Option<String>,
    pub surname: Option<String>,
    pub given_names: Option<String>,
    pub passport_number: Option<String>,
    pub nationality: Option<String>,
    pub document_expiry: Option<String>,
    pub consent_version: String,
}

/// Its secret must not reach a log.
impl std::fmt::Debug for KycSubmitInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KycSubmitInput").finish_non_exhaustive()
    }
}

impl KycSubmitInput {
    pub fn from_json(v: &Value) -> Option<Self> {
        todo!()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KycSubmitError {
    ChallengeMissing,
    ChallengeExpired,
    ChallengeMismatch,
    DocumentNumberInvalid,
    DocumentDetailsMissing,
    PathNotOwned,
    IdentityHashingUnavailable,
    DocumentUnreadable,
    TierMismatch,
    AlreadyPending,
    DuplicateIdentity,
    Rejected,
}

#[derive(Clone, Debug)]
pub struct Submitted {
    pub verification_id: String,
}

pub async fn submit_kyc_for_review(
    ctx: Cx,
    profile: Uuid,
    account_name: String,
    input: KycSubmitInput,
    now: DbTime,
) -> Result<Result<Submitted, KycSubmitError>, Error> {
    todo!()
}

pub fn read_document(input: &KycSubmitInput, current_year: i32) -> Option<DocumentRead> {
    todo!()
}
