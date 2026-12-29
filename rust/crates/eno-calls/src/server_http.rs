//! `src/lib/calls/server/http.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.
//!
//! Others also import `boundedCapabilities`.

use eno_core::cx::Cx;

use crate::server_config::RelayProvider;
use crate::server_relay::RelayGrant;
use crate::server_session::CallSessionRow;
use crate::server_session::EndedCallRow;
use axum::body::Body;
use axum::http::HeaderMap;
use eno_base::calls_types::CallEndReason;
use eno_base::calls_types::CallRole;
use eno_core::cx::Error;
use eno_db::Db;
use eno_guard::ApiError;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

/// ⛔ Its servers come with a password, so it has no `Debug`.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayForClient {
    pub provider: RelayProvider,
    pub ice_servers: Vec<Value>,
    /// Always "relay".
    pub ice_transport_policy: &'static str,
    pub expires_at: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerCard {
    pub name: Option<String>,
    pub avatar_url: Option<String>,
    pub verified: bool,
    pub member_since: Option<String>,
    pub side: Option<String>,
}

pub async fn participant_call(
    cx: &Cx,
    call_id: &str,
    profile_id: &str,
) -> Result<(CallSessionRow, CallRole), ApiError> {
    todo!()
}

pub async fn peer_card(
    db: &Db,
    peer: Option<Uuid>,
    buyer: Option<Uuid>,
) -> Result<PeerCard, Error> {
    todo!()
}

pub async fn read_json_capped(
    headers: &HeaderMap,
    body: Body,
    max_chars: usize,
) -> Result<Value, ApiError> {
    todo!()
}

pub fn capabilities_within_bound(v: Option<&Value>) -> bool {
    todo!()
}

pub fn relay_for_client(g: &RelayGrant) -> RelayForClient {
    todo!()
}

pub async fn end_by_participant(
    cx: &Cx,
    row: &CallSessionRow,
    role: &CallRole,
    profile_id: &str,
    tab_id: &str,
    claimed: &CallEndReason,
) -> Result<Option<EndedCallRow>, ApiError> {
    todo!()
}
