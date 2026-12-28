//! `src/lib/classroom/sweep.ts`; unit `area:cron-classroom-sweep#1`, note `area-cron-classroom-sweep-1.md`.

use eno_core::cx::Cx;
use eno_db::DbError;
use serde::Serialize;

pub const ABANDON_AFTER_S: f64 = 120.0;

pub const ASSESS_STALE_S: f64 = 120.0;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepResult {
    pub ended: u64,
    pub assess_failed: u64,
    pub turns_failed: u64,
    pub invites_expired: u64,
    pub erased: u64,
    pub reports: u64,
    pub voices_erased: u64,
}

pub async fn sweep_classroom(app: &Cx, kill_all: bool) -> Result<SweepResult, DbError> {
    todo!()
}
