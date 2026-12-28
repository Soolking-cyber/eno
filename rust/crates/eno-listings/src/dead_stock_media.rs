//! `src/lib/core/dead-stock-media.ts`; unit `area:cron-dead-stock#1`, note `area-cron-dead-stock-1.md`.

use eno_core::cx::Error;
use eno_db::Db;
use eno_db::DbTime;
use eno_fetch::storage::Storage;
use serde::Serialize;
use std::time::Duration;

#[derive(Clone, Debug, Serialize)]
pub struct MediaResult {
    pub removed: u64,
    pub dropped: u64,
    pub failed: u64,
    pub remaining: i64,
    pub queued: i64,
}

pub async fn sweep_dead_stock_media(
    db: &Db,
    storage: &Storage,
    now: DbTime,
    budget: Duration,
) -> Result<MediaResult, Error> {
    todo!()
}
