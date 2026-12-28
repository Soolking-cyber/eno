//! `src/lib/calls/server/session.ts`; unit `shared:lib/calls/server#2`, note `shared-lib_calls_server-2.md`.

use eno_core::cx::Cx;

use crate::protocol::EndReason;
use crate::protocol::IceCandidate;
use crate::protocol::ResyncSnapshot;
use crate::server_config::RelayProvider;
use eno_base::calls_types::CallEndReason;
use eno_base::calls_types::CallMedia;
use eno_base::calls_types::CallRole;
use eno_core::cx::Error;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_db::Tx;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct SweepOptions {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct EndedCallRow {}

#[derive(Clone, Debug, PartialEq)]
pub struct CallSessionRow {
    pub id: String,
    pub conversation_id: String,
    pub caller_id: Option<String>,
    pub callee_id: Option<String>,
    pub caller_hash: String,
    pub callee_hash: String,
    pub caller_tag: Option<String>,
    pub callee_tag: Option<String>,
    pub media: CallMedia,
    pub state: Value,
    pub end_reason: Option<Value>,
    pub protocol_version: f64,
    pub edition: String,
    pub relay_provider: RelayProvider,
    pub caller_tab: String,
    pub callee_tab: Option<String>,
    pub caller_commit: String,
    pub callee_nonce: Option<String>,
    pub caller_reveal: Option<String>,
    pub caller_hold: Option<bool>,
    pub caller_hold_seq: Option<f64>,
    pub callee_hold: Option<bool>,
    pub callee_hold_seq: Option<f64>,
    pub caller_relay_user: Option<String>,
    pub callee_relay_user: Option<String>,
    pub caller_caps: Value,
    pub callee_caps: Value,
    pub ringing_at: DbTime,
    pub accepted_at: Option<DbTime>,
    pub ready_at: Option<DbTime>,
    pub connected_at: Option<DbTime>,
    pub ended_at: Option<DbTime>,
    pub caller_heartbeat_at: Option<DbTime>,
    pub callee_heartbeat_at: Option<DbTime>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ProtocolError {}

#[derive(Clone, Debug)]
pub struct NegRow {
    pub neg_id: f64,
    pub offer_sdp: Option<String>,
    pub offer_meta: Option<Value>,
    pub answer_sdp: Option<String>,
    pub caller_candidates: Vec<IceCandidate>,
    pub callee_candidates: Vec<IceCandidate>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct RelayedEvent {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RelayOutcome {
    #[serde(rename = "relayed")]
    Relayed,
    #[serde(rename = "duplicate")]
    Duplicate,
    #[serde(rename = "gone")]
    Gone,
    #[serde(rename = "wrong_tab")]
    WrongTab,
    #[serde(rename = "full")]
    Full,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeartbeatInput {
    pub call_id: String,
    pub profile_id: String,
    pub tab_id: String,
    pub connected: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EndInput {
    pub call_id: String,
    pub reason: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_states: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AcceptRefusal {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptInput {
    pub call_id: String,
    pub callee_id: String,
    pub tab_id: String,
    pub callee_caps: Value,
    pub callee_relay_user: String,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct StartResult {}

#[derive(Clone, Debug, PartialEq)]
pub struct StartInput {
    pub conversation_id: String,
    pub caller_id: String,
    pub callee_id: String,
    pub media: CallMedia,
    pub protocol_version: f64,
    pub edition: String,
    pub relay: RelayProvider,
    pub caller_tab: String,
    pub caller_caps: Value,
    pub caller_relay_user: String,
    pub start_id: String,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct CallError {}

pub const RING_TIMEOUT_S: i32 = 45;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Caller,
    Callee,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Audio,
    Video,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ringing,
    Accepted,
    Ready,
    Connected,
    Ended,
}

#[derive(Clone, Debug)]
pub struct CallRow {}

#[derive(Clone, Debug)]
pub struct EndedCall {
    pub row: CallRow,
    pub connected_secs: Option<f64>,
}

/// The note gives no type for `reason`.
#[derive(Clone, Debug)]
pub struct Ended {
    pub call: EndedCall,
    pub reason: EndReason,
}

#[derive(Clone, Debug)]
pub struct PartyKey();

impl PartyKey {
    pub fn hash(&self, id: Uuid) -> String {
        todo!()
    }
}

#[derive(Clone, Debug)]
pub struct Calls {
    pub db: Db,
    pub key: PartyKey,
    pub blocking_on: bool,
    pub production: bool,
}

pub async fn load_call(cx: &Cx, id: Uuid) -> Result<Option<CallRow>, DbError> {
    todo!()
}

pub async fn start_call(cx: &Cx, i: StartInput) -> Result<StartResult, CallError> {
    todo!()
}

pub async fn accept_call(
    cx: &Cx,
    i: AcceptInput,
) -> Result<Result<CallRow, AcceptRefusal>, CallError> {
    todo!()
}

pub async fn end_call(cx: &Cx, i: EndInput) -> Result<Option<EndedCall>, CallError> {
    todo!()
}

pub async fn end_call_in(tx: &mut Tx<'_>, i: &EndInput) -> Result<Option<EndedCall>, CallError> {
    todo!()
}

pub async fn heartbeat(cx: &Cx, i: HeartbeatInput) -> Result<Option<CallRow>, DbError> {
    todo!()
}

pub async fn relay_client_event(
    cx: &Cx,
    call: Uuid,
    who: Uuid,
    e: RelayedEvent,
) -> Result<RelayOutcome, CallError> {
    todo!()
}

pub fn build_snapshot(
    row: &CallRow,
    role: Role,
    negs: Vec<NegRow>,
) -> Result<ResyncSnapshot, ProtocolError> {
    todo!()
}

pub async fn snapshot_for(cx: &Cx, row: &CallRow, role: Role) -> Result<ResyncSnapshot, CallError> {
    todo!()
}

pub async fn sweep_stale(cx: &Cx, o: SweepOptions) -> Result<Vec<Ended>, CallError> {
    todo!()
}

pub async fn end_calls_between(
    cx: &Cx,
    a: Uuid,
    b: Uuid,
    r: EndReason,
) -> Result<Vec<EndedCall>, CallError> {
    todo!()
}

pub async fn end_calls_of_in(
    tx: &mut Tx<'_>,
    who: Uuid,
    r: EndReason,
) -> Result<Vec<EndedCall>, CallError> {
    todo!()
}

pub async fn abandon_start(
    cx: &Cx,
    convo: &str,
    caller: Uuid,
    start_id: &str,
) -> Result<Vec<Ended>, CallError> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn call_clock(cx: &Cx, call_id: &str) -> Result<Option<Value>, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub fn end_reason_for(row: &Value, role: &CallRole) -> Option<CallEndReason> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn pair_call_counts(cx: &Cx, caller_id: &str, callee_id: &str) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn purge_old_telemetry(cx: &Cx) -> Result<f64, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn ringing_call_for(cx: &Cx, profile_id: &str) -> Result<Option<String>, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn stamp_sweep(cx: &Cx) -> Result<(), Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn sweep_is_fresh(cx: &Cx) -> Result<bool, Error> {
    todo!()
}
