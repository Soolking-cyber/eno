//! `src/lib/classroom/spatius.ts`; unit `area:classroom#5`, note `area-classroom-5.md`.

use eno_db::DbTime;
use eno_guard::Secret;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Http {}

#[derive(Clone, Debug)]
pub struct SpatiusConfig {
    pub api_key: Secret,
    pub app_id: String,
    pub region: &'static str,
    pub console: &'static str,
}

pub fn spatius_config() -> Option<SpatiusConfig> {
    todo!()
}

pub fn token_expire_at(ends_at: DbTime, now: DbTime) -> i64 {
    todo!()
}

#[derive(Clone, Debug)]
pub struct SpatiusError {
    pub status: Option<u16>,
}

pub async fn mint_session_token(
    http: &Http,
    cfg: &SpatiusConfig,
    expire_at: i64,
) -> Result<String, SpatiusError> {
    todo!()
}
