//! `src/lib/classroom/stt-grant.ts`; unit `area:classroom#5`, note `area-classroom-5.md`.

use crate::soniox::SttSettings;
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::ApiError;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct HeardSession {}

#[derive(Clone)]
pub struct SttGrant {
    pub api_key: String,
    pub url: &'static str,
    pub model: String,
    pub settings: SttSettings,
    pub language_hints: [&'static str; 2],
}

/// Its secret must not reach a log.
impl std::fmt::Debug for SttGrant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SttGrant").finish_non_exhaustive()
    }
}

pub const STT_KEYS_PER_SESSION: i32 = 12;

pub async fn stt_grant(
    app: &Cx,
    session_id: &str,
    account_id: Uuid,
    now: DbTime,
) -> Result<SttGrant, ApiError> {
    todo!()
}

pub async fn stt_allowed(
    app: &Cx,
    session_id: &str,
    account_id: Uuid,
    now: DbTime,
) -> Result<HeardSession, ApiError> {
    todo!()
}
