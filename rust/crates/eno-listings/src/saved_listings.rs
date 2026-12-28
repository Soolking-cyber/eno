//! `src/lib/saved-listings.ts`; unit `area:saved-listings#1`, note `area-saved-listings-1.md`.

use eno_core::edition_scope::EditionScope;
use eno_db::Db;
use eno_db::DbTime;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct SavedError {}

pub const SAVED_LISTINGS_CAP: i64 = 5000;

pub const SAVED_IDS_PER_WRITE: usize = 200;

pub const SAVED_KEEPABLE_STATUSES: [&str; 4] = ["active", "sold", "expired", "stale"];

pub fn is_saved_listing_id(s: &str) -> bool {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedWriteResult {
    Ok,
    LimitReached,
}

#[derive(Clone, Debug)]
pub struct SavedWrite {
    pub result: SavedWriteResult,
    pub not_stored: Vec<String>,
}

pub async fn saved_listing_ids(
    db: &Db,
    scope: &EditionScope,
    profile_id: &str,
) -> Result<Vec<String>, SavedError> {
    todo!()
}

pub async fn write_saved_listings(
    db: &Db,
    scope: &EditionScope,
    profile_id: &str,
    add: &[String],
    remove: &[String],
    now: DbTime,
) -> Result<SavedWrite, SavedError> {
    todo!()
}
