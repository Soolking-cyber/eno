//! `src/lib/calls/server/relay.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.

use eno_core::cx::{Config, Cx};

use crate::server_config::RelayProvider;
use eno_db::DbTime;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Clone, PartialEq)]
pub struct RelayGrant {
    pub provider: RelayProvider,
    pub ice_servers: Vec<Value>,
    pub handle: String,
    pub expires_at: f64,
}

/// Its servers come with a password, which must not reach a log.
impl std::fmt::Debug for RelayGrant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayGrant").finish_non_exhaustive()
    }
}

pub fn relay_allow_list(provider: &RelayProvider) -> HashSet<String> {
    todo!()
}

pub fn relay_configured(config: &Config, provider: &RelayProvider) -> bool {
    todo!()
}

pub async fn mint_relay_credential(
    cx: &Cx,
    provider: &RelayProvider,
    now: DbTime,
) -> Option<RelayGrant> {
    todo!()
}

pub async fn revoke_relay_credential(cx: &Cx, provider: &RelayProvider, handle: Option<&str>) {
    todo!()
}
