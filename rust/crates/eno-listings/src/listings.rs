//! `src/lib/core/listings.ts`; unit `shared:lib/core#4`, note `shared-lib_core-4.md`.

use eno_core::cx::Cx;
use eno_core::cx::Error;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListingUpdateErrorCode {
    #[serde(rename = "not_found")]
    NotFound,
    #[serde(rename = "title_too_short")]
    TitleTooShort,
    #[serde(rename = "no_phone_in_listing")]
    NoPhoneInListing,
    #[serde(rename = "invalid_price")]
    InvalidPrice,
    #[serde(rename = "urgent_quota")]
    UrgentQuota,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListingStatusErrorCode {
    #[serde(rename = "invalid_status")]
    InvalidStatus,
    #[serde(rename = "not_found")]
    NotFound,
    #[serde(rename = "account_held")]
    AccountHeld,
    #[serde(rename = "account_suspended")]
    AccountSuspended,
    #[serde(rename = "released_charge_listing_cap")]
    ReleasedChargeListingCap,
    #[serde(rename = "licence_check_required")]
    LicenceCheckRequired,
    #[serde(rename = "review_seat_listing")]
    ReviewSeatListing,
    #[serde(rename = "job_residence_wording")]
    JobResidenceWording,
    #[serde(rename = "job_discrimination")]
    JobDiscrimination,
    #[serde(rename = "job_candidate_fee")]
    JobCandidateFee,
    #[serde(rename = "job_adult_venue")]
    JobAdultVenue,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct DeleteHold {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct DeleteResult {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct CreateInput {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct CreateError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PublishDecision {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct SalePatch {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct SaleFactsGuard {}

#[derive(Clone, Debug, PartialEq)]
pub enum VideoField {
    Set(String),
    Clear,
    Ignore,
}

pub fn parse_video_field(v: Option<&Value>) -> VideoField {
    todo!()
}

#[derive(Clone, Debug)]
pub struct SoldMeta {
    pub channel: Option<String>,
    pub buyer_profile_id: Option<String>,
    pub platform: Option<String>,
    pub sale: Option<SalePatch>,
    pub expect: Option<SaleFactsGuard>,
}

#[derive(Clone, Debug)]
pub struct Refusal {
    pub code: u16,
    pub error: &'static str,
    pub detail: Option<String>,
}

pub async fn set_status(
    cx: &Cx,
    id: &str,
    status: &str,
    meta: Option<SoldMeta>,
    decision: Option<PublishDecision>,
) -> Result<Result<String, Refusal>, Error> {
    todo!()
}

pub async fn confirm(cx: &Cx, id: &str, profile_id: Uuid) -> Result<Result<bool, Refusal>, Error> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct UpdateOpts {
    pub photo_refusal: bool,
    pub require_apply_by: bool,
}

/// The note gives no type for `held`, `unpublished`.
#[derive(Clone, Debug)]
pub struct Saved {
    pub held: String,
    pub unpublished: String,
}

pub async fn update(
    cx: &Cx,
    id: &str,
    body: &Map<String, Value>,
    opts: UpdateOpts,
) -> Result<Result<Saved, Refusal>, Error> {
    todo!()
}

/// The note gives no type for `held`.
#[derive(Clone, Debug)]
pub struct Created {
    pub id: String,
    pub verified: bool,
    pub held: String,
}

pub async fn create(cx: &Cx, input: CreateInput) -> Result<Created, CreateError> {
    todo!()
}

pub async fn delete(cx: &Cx, id: &str) -> Result<DeleteResult, Error> {
    todo!()
}

pub const fn delete_hold_message(r: DeleteHold) -> &'static str {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn create_listing_core(cx: &Cx, input: &Value) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn delete_listing_core(cx: &Cx, listing_id: &str) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn update_listing_core(cx: &Cx, listing_id: &str, body: &Value) -> Result<Value, Error> {
    todo!()
}
