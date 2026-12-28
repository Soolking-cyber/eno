//! `src/lib/calls/server/config.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.

use eno_db::Db;
use eno_db::DbError;
use std::collections::HashSet;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallsMode {
    Off,
    Staff,
    Beta,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RelayProvider {
    Cloudflare,
    Eno,
}

#[derive(Clone, Debug)]
pub struct CallsConfig {
    pub mode: CallsMode,
    pub cohort: HashSet<String>,
    pub video: bool,
    pub relay: RelayProvider,
    pub read_ok: bool,
}

pub const SWEEP_FRESH_S: i64 = 300;

pub const MODE_ALL_OPEN: bool = false;

pub async fn read_calls_config(db: &Db) -> Arc<CallsConfig> {
    todo!()
}

pub fn reset_calls_config_cache() {
    todo!()
}

pub async fn calls_enabled_for(db: &Db, p: Uuid) -> Result<(bool, Arc<CallsConfig>), DbError> {
    todo!()
}
