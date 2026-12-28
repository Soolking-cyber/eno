//! `src/lib/core/dead-stock.ts`; unit `area:cron-dead-stock#1`, note `area-cron-dead-stock-1.md`.

use eno_core::cx::Error;
use eno_db::Db;
use eno_db::DbTime;
use serde::Serialize;

#[derive(Clone, Debug)]
pub struct DeadStockOptions {
    pub dry_run: bool,
    pub max_rows: Option<usize>,
    pub seed_from_updated_at: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeadStockResult {
    pub archive_expired: u64,
    pub deleted: u64,
    pub media_queued: u64,
    pub seen: u64,
    pub revived: u64,
    pub remaining: i64,
    pub dry_run: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub if_seeded: Option<i64>,
}

pub async fn purge_dead_stock(
    db: &Db,
    now: DbTime,
    o: DeadStockOptions,
) -> Result<DeadStockResult, Error> {
    todo!()
}
