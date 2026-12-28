//! `src/lib/admin-reports.ts`; unit `area:admin-ai-review#1`, note `area-admin-ai-review-1.md`.

use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use std::collections::HashMap;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Verdict {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct VerdictError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Evidence {}

#[derive(Clone, Debug)]
pub struct RawReport {
    pub id: String,
    pub reporter_profile_id: Option<Uuid>,
    pub listing_id: Option<String>,
    pub conversation_id: Option<String>,
    pub target_seller_id: Option<String>,
    pub target_profile_id: Option<Uuid>,
}

#[derive(Clone, Debug)]
pub struct Reporter {
    pub id: Uuid,
    pub name: String,
    pub email: Option<String>,
    pub trust_score: i32,
    pub strikes: i32,
    pub seller_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ReportContext {
    pub reporter_by_id: HashMap<Uuid, Reporter>,
    pub convo_by_report_id: HashMap<String, String>,
}

pub async fn report_context(db: &Db, reports: &[RawReport]) -> Result<ReportContext, DbError> {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Listing,
    Account,
    Chat,
    Content,
}

#[derive(Clone, Debug)]
pub struct TargetListing {
    pub id: String,
    pub title: String,
    pub price: f64,
    pub currency: String,
    pub image: Option<String>,
    pub category: String,
    pub location: String,
}

/// The note gives no type for `kind`.
#[derive(Clone, Debug)]
pub struct TargetInfo {
    pub kind: String,
    pub name: String,
    pub trust_score: Option<i32>,
    pub trust_tier: Option<String>,
    pub seller_id: Option<String>,
    pub profile_id: Option<Uuid>,
    pub is_guest: bool,
    pub listing: Option<TargetListing>,
}

pub async fn target_context(
    db: &Db,
    reports: &[RawReport],
) -> Result<HashMap<String, TargetInfo>, DbError> {
    todo!()
}

pub fn report_target_key(r: &RawReport) -> String {
    todo!()
}

pub fn build_prompt(e: &Evidence, now: DbTime) -> String {
    todo!()
}

pub fn read_verdict(text: &str) -> Result<Verdict, VerdictError> {
    todo!()
}
