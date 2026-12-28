//! `src/lib/scam-hold.ts`; unit `area:admin-enforcement#1`, note `area-admin-enforcement-1.md`.

use axum::body::Bytes;
use axum::response::Response;
use eno_base::enforcement_machine::EnforcementState;
use eno_base::trust_math::ScamStage;
use eno_core::cx::Config;
use eno_core::cx::Cx;
use eno_core::cx::Error;
use eno_db::Db;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScamHoldRefusalCode {
    #[serde(rename = "plan_required")]
    PlanRequired,
    #[serde(rename = "not_active")]
    NotActive,
    #[serde(rename = "no_scam_hold")]
    NoScamHold,
    #[serde(rename = "release_too_soon")]
    ReleaseTooSoon,
    #[serde(rename = "open_reports")]
    OpenReports,
    #[serde(rename = "identity_unverified")]
    IdentityUnverified,
    #[serde(rename = "identity_linked")]
    IdentityLinked,
    #[serde(rename = "legacy_charge")]
    LegacyCharge,
    #[serde(rename = "choose_reports")]
    ChooseReports,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AdminEmail {}

pub async fn post_enforcement_admin(cx: &Cx, admin: AdminEmail, body: Bytes) -> Response {
    todo!()
}

#[derive(Clone, Debug)]
pub struct ScamChargeView {
    pub report_id: Option<String>,
    pub stage: ScamStage,
    pub confirmed_at: String,
    pub listing_id: Option<String>,
    pub reason: Option<String>,
    pub report_status: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ScamHoldRefusal {
    PlanRequired { min: u32 },
    NotActive,
    NoScamHold,
    ReleaseTooSoon { eligible_at: String },
    OpenReports { count: i64, report_ids: Vec<String> },
    IdentityUnverified,
    IdentityLinked { linked_profile_ids: Vec<Uuid> },
    LegacyCharge,
    ChooseReports { charges: Vec<ScamChargeView> },
}

#[derive(Clone, Debug)]
pub struct ScamHoldOutcome {
    pub state: EnforcementState,
    pub charges: usize,
    pub remaining: Option<usize>,
    pub held: u64,
}

pub async fn scam_charges_for_action(
    db: &Db,
    cfg: &Config,
    action_id: &str,
) -> Result<Option<Vec<ScamChargeView>>, Error> {
    todo!()
}

pub async fn profile_has_scam_hold(db: &Db, cfg: &Config, profile: Uuid) -> Result<bool, Error> {
    todo!()
}

pub async fn release_scam_hold(
    cx: &Cx,
    action_id: &str,
    admin: &str,
    plan: &str,
    now_ms: i64,
) -> Result<Result<ScamHoldOutcome, ScamHoldRefusal>, Error> {
    todo!()
}

pub async fn overturn_scam_hold(
    cx: &Cx,
    action_id: &str,
    admin: &str,
    report_ids: Option<&[String]>,
) -> Result<Result<ScamHoldOutcome, ScamHoldRefusal>, Error> {
    todo!()
}
