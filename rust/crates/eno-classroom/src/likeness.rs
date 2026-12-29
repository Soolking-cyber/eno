//! `src/lib/classroom/likeness.ts`; unit `area:admin-classroom#1`, note `area-admin-classroom-1.md`.
//!
//! The likenesses to delete at Spatius. The database fills the queue itself (the `ClassroomAvatar_queue_likeness` trigger); an admin
//! deletes each one in Spatius Studio and ticks it off.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::{Db, DbError, sqlx};
use time::OffsetDateTime;

#[derive(Clone, Debug)]
pub struct PendingLikeness {
    pub spatius_avatar_id: String,
    pub reason: String,
    pub queued_at: OffsetDateTime,
}

/// The oldest hundred that wait. A database the classroom tables have not reached yet has nothing queued.
///
/// # Errors
/// The database did not answer.
pub async fn pending_likeness_deletions(db: &Db) -> Result<Vec<PendingLikeness>, DbError> {
    let rows: Result<Vec<(String, String, OffsetDateTime)>, sqlx::Error> = sqlx::query_as(
        "SELECT spatius_avatar_id, reason, queued_at FROM public.classroom_likeness_deletion WHERE done_at IS NULL ORDER BY queued_at, spatius_avatar_id LIMIT 100",
    )
    .fetch_all(db)
    .await;
    match rows.map_err(DbError::from) {
        Ok(rows) => Ok(rows
            .into_iter()
            .map(|(spatius_avatar_id, reason, queued_at)| PendingLikeness {
                spatius_avatar_id,
                reason,
                queued_at,
            })
            .collect()),
        Err(error) if error.sqlstate().as_deref() == Some("42P01") => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// Ticked off by `admin`. How many rows that was: none is no error.
///
/// # Errors
/// The database did not answer, or has no such table.
pub async fn mark_likeness_deleted(
    db: &Db,
    spatius_avatar_id: &str,
    admin: &str,
) -> Result<u64, DbError> {
    let done = sqlx::query(
        "UPDATE public.classroom_likeness_deletion SET done_at = now(), done_by = $2 WHERE spatius_avatar_id = $1 AND done_at IS NULL",
    )
    .bind(spatius_avatar_id)
    .bind(admin)
    .execute(db.one_write())
    .await?;
    Ok(done.rows_affected())
}
