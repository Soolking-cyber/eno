//! `src/lib/classroom/likeness.ts`; unit `area:admin-classroom#1`, note `area-admin-classroom-1.md`.

use eno_db::Db;
use eno_db::DbError;
use time::OffsetDateTime;

#[derive(Clone, Debug)]
pub struct PendingLikeness {
    pub spatius_avatar_id: String,
    pub reason: String,
    pub queued_at: OffsetDateTime,
}

pub async fn pending_likeness_deletions(db: &Db) -> Result<Vec<PendingLikeness>, DbError> {
    todo!()
}

pub async fn mark_likeness_deleted(
    db: &Db,
    spatius_avatar_id: &str,
    admin: &str,
) -> Result<u64, DbError> {
    todo!()
}
