//! `src/lib/api/webhook-owner.ts`; unit `area:webhooks#1`, note `area-webhooks-1.md`.

use eno_db::Db;
use eno_db::DbError;
use eno_oauth::agent_auth::Caller;

#[derive(Clone)]
pub struct OwnedHook {
    pub seller_id: String,
    pub secret: String,
}

/// Its secret must not reach a log.
impl std::fmt::Debug for OwnedHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnedHook").finish_non_exhaustive()
    }
}

pub async fn owned_hook(db: &Db, caller: &Caller, id: &str) -> Result<Option<OwnedHook>, DbError> {
    todo!()
}
