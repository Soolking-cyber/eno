//! What the queues of the admin pages read (`src/components/admin`); unit `gap-pages#4`, note `gap-pages-4.md`.

use eno_core::edition_scope::EditionScope;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_messages::admin_reports::Reporter;
use eno_messages::reported_content::ReportedContent;
use eno_trust::licence_stamp::LicenceState;
use std::collections::HashMap;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Sections {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AisleRow {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Section {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ReportRow {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ModCase {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct CaseContext {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct LicenceQueueCounts {}

#[derive(Clone, Debug)]
pub struct PageCaller {
    pub viewer: Option<Uuid>,
    pub admin: Option<String>,
}

pub async fn licence_queue_counts(
    db: &Db,
    scope: &EditionScope,
    now_ms: f64,
) -> Result<LicenceQueueCounts, DbError> {
    todo!()
}

pub async fn reported_content_for(
    db: &Db,
    reports: &[String],
) -> Result<HashMap<String, ReportedContent>, DbError> {
    todo!()
}

pub fn rank_cases(open: &[ReportRow], ctx: &CaseContext, now: DbTime) -> Vec<ModCase> {
    todo!()
}

pub fn credibility(r: Option<&Reporter>) -> f64 {
    todo!()
}

pub fn licence_section_of(s: LicenceState, verified: bool, status: &str) -> Option<Section> {
    todo!()
}

pub fn group_licence_rows(rows: &[AisleRow], now_ms: f64) -> Sections {
    todo!()
}
