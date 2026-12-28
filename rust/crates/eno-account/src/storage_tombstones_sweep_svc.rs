//! `src/lib/core/storage-tombstones-sweep.svc.ts`; unit `area:cron-storage-tombstones#1`, note `area-cron-storage-tombstones-1.md`.

use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_fetch::storage::Storage;
use indexmap::IndexMap;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq)]
pub enum LaneReasons {
    In(Vec<String>),
    NotIn(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct SweepLane {
    pub reasons: LaneReasons,
    pub max_batches: Option<u32>,
    pub budget_ms: Option<i64>,
}

pub fn daily_lane() -> SweepLane {
    todo!()
}

#[derive(Clone, Debug, Serialize)]
pub struct TombstoneSweep {
    pub removed: u64,
    pub dropped: u64,
    pub failed: u64,
    pub skipped: u64,
    pub remaining: i64,
    pub queued: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TombstoneStatus {
    pub queued: i64,
    pub due: i64,
    pub failing: i64,
    pub oldest_due_at: Option<DbTime>,
    pub oldest_queued_at: Option<DbTime>,
    pub by_reason: IndexMap<String, i64>,
    pub checked_at: DbTime,
}

pub async fn tombstone_status(db: &Db, now: DbTime) -> Result<TombstoneStatus, DbError> {
    todo!()
}

pub async fn sweep_tombstones(
    db: &Db,
    storage: &Storage,
    now: DbTime,
    limit: i64,
    lane: &SweepLane,
) -> Result<TombstoneSweep, DbError> {
    todo!()
}
