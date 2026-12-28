//! `src/lib/core/dashboard.ts`; unit `area:dashboard#1`, note `area-dashboard-1.md`.

use eno_core::cx::Cx;
use eno_core::edition_scope::RequestMemo;
use eno_db::Db;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Profile {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct DashFull {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct DashSummary {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct DashError {}

pub async fn dashboard_summary_core(db: &Db, p: &Profile) -> Result<DashSummary, DashError> {
    todo!()
}

pub async fn dashboard_stats_core(
    ctx: &Cx,
    memo: Option<&RequestMemo>,
    p: &Profile,
    include_support_desk: bool,
) -> Result<DashFull, DashError> {
    todo!()
}
