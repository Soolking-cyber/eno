//! `src/lib/teachers/dm-lock.ts`; unit `shared:lib/teachers#1`, note `shared-lib_teachers-1.md`.

use eno_db::DbError;
use eno_db::LockKey;
use eno_db::Tx;
use uuid::Uuid;

/// Serializes everything that decides whether this account may open a new teacher thread. Opening one takes it before it counts
/// again, and revoking an identity takes it before it writes, so the revocation is seen or waits.
pub async fn teacher_dm_lock(tx: &mut Tx<'_>, profile_id: Uuid) -> Result<(), DbError> {
    tx.lock(&LockKey::text(format!("teacher-dm:{profile_id}")))
        .await
}
