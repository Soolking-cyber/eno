//! `src/lib/kyc/review.ts`; unit `area:admin-identity#2`, note `area-admin-identity-2.md`.

use eno_core::cx::Cx;
use eno_core::cx::Error;
use eno_db::DbTime;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Captures {}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KycQueueItem {
    pub id: String,
    pub tier: String,
    pub profile_id: Option<Uuid>,
    pub full_name: Option<String>,
    pub nationality: Option<String>,
    pub nationality_suggested: Option<Value>,
    pub nationality_from_mrz: Option<bool>,
    pub read_disagreement: Option<Value>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub account_name: Option<String>,
    pub document_expires_at: Option<DbTime>,
    pub submitted_at: DbTime,
    pub method: String,
    pub document_url: Option<String>,
    pub selfie_url: Option<String>,
    pub checks_passed: Value,
}

/// It names a person or holds a secret: neither may reach a log.
impl std::fmt::Debug for KycQueueItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KycQueueItem").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Approve,
    Reject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reviewed {
    Verified,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewRefusal {
    NotFound,
    NotPending,
    ExpiredAtReview,
    DuplicateIdentity,
    StillPending,
    EvidenceUnavailable,
    NationalityInvalid,
    NumberRequired,
    NumberMismatch,
    ExpiryRequired,
    Failed,
}

#[derive(Clone)]
pub struct ReviewInput {
    pub verification_id: String,
    pub admin: String,
    pub decision: Decision,
    pub note: Option<String>,
    pub nationality: Option<String>,
    pub passport_number: Option<String>,
    pub document_expiry: Option<String>,
    pub now: DbTime,
}

/// Its secret must not reach a log.
impl std::fmt::Debug for ReviewInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReviewInput").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorrectionRefusal {
    NotFound,
    NotVerified,
    NationalityInvalid,
    ResidenceInvalid,
    ResidenceProviderOwned,
    NoteRequired,
    Conflict,
}

#[derive(Clone, Debug)]
pub struct CorrectionInput {
    pub verification_id: String,
    pub admin: String,
    pub nationality: Option<String>,
    pub residence_country: Option<String>,
    pub note: String,
    pub now: DbTime,
}

pub async fn list_kyc_queue(ctx: &Cx, limit: i64) -> Result<Vec<KycQueueItem>, Error> {
    todo!()
}

pub async fn resign_kyc_captures(ctx: &Cx, id: &str) -> Result<Captures, Error> {
    todo!()
}

pub async fn review_kyc_case(
    ctx: Cx,
    input: ReviewInput,
) -> Result<Result<Reviewed, ReviewRefusal>, Error> {
    todo!()
}

pub async fn correct_verified_identity(
    ctx: Cx,
    input: CorrectionInput,
) -> Result<Result<bool, CorrectionRefusal>, Error> {
    todo!()
}
