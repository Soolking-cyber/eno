//! `src/lib/core/listing-tombstone-retention.ts`; unit `area:cron-listing-tombstone-retention#1`, note `area-cron-listing-tombstone-retention-1.md`.

use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use serde::Serialize;

pub const LISTING_TOMBSTONE_RETENTION_DAYS: i64 = 366;

pub const LISTING_MEDIA_RETENTION_DAYS: i64 = 350;

pub const SOLD_TOMBSTONE_RETENTION_DAYS: i64 = 3 * 365 + 1;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListingRetentionResult {
    pub scrubbed: u32,
    pub media_purged: u32,
    pub held: u32,
    pub remaining: u32,
    pub no_audit_row: u32,
}

pub async fn sweep_listing_tombstone_retention(
    db: &Db,
    storage_host: &str,
    now: DbTime,
) -> Result<ListingRetentionResult, DbError> {
    todo!()
}
