//! `src/lib/calls/server/eligibility.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.

use std::sync::Arc;

use axum::http::StatusCode;
use eno_core::cx::Cx;

use crate::server_config::CallsConfig;
use eno_base::calls_types::CallEndReason;
use eno_base::calls_types::CallMedia;
use eno_core::cx::Error;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

/// As the routes answer it: `{"error": error}` with this status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub error: CallRefusalCode,
    pub status: StatusCode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CallRefusalCode {
    #[serde(rename = "not_participant")]
    NotParticipant,
    #[serde(rename = "blocked")]
    Blocked,
    #[serde(rename = "rate_limited")]
    RateLimited,
    #[serde(rename = "calls_unavailable")]
    CallsUnavailable,
    #[serde(rename = "calls_not_verified")]
    CallsNotVerified,
    #[serde(rename = "calls_peer_not_verified")]
    CallsPeerNotVerified,
    #[serde(rename = "calls_consent_required")]
    CallsConsentRequired,
    #[serde(rename = "calls_thread_unavailable")]
    CallsThreadUnavailable,
    #[serde(rename = "calls_cooldown")]
    CallsCooldown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationForCall {
    pub id: String,
    pub buyer_profile_id: Uuid,
    pub seller_profile_id: Option<Uuid>,
    pub seller_id: String,
    pub listing_id: Option<String>,
    pub visa_application_id: Option<String>,
    pub listing_type: Option<String>,
}

pub async fn load_conversation_for_call(
    db: &Db,
    id: &str,
) -> Result<Option<ConversationForCall>, DbError> {
    todo!()
}

pub fn counterpart_of(c: &ConversationForCall, p: Uuid) -> Option<Uuid> {
    todo!()
}

pub async fn thread_permit_refusal(
    cx: &Cx,
    convo: &ConversationForCall,
    profile_id: Uuid,
) -> Result<Option<Refusal>, Error> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct Permit {
    pub callee_id: Uuid,
    pub teacher_thread: bool,
    pub config: Arc<CallsConfig>,
}

pub async fn call_permit(
    cx: &Cx,
    convo: &ConversationForCall,
    caller_id: Uuid,
    media: CallMedia,
    now: DbTime,
) -> Result<Result<Permit, Refusal>, Error> {
    todo!()
}

pub async fn live_call_refusal(
    db: &Db,
    caller: Option<Uuid>,
    callee: Option<Uuid>,
    media: &str,
) -> Result<Option<CallEndReason>, Error> {
    todo!()
}

pub async fn has_call_consent(
    cx: &Cx,
    conversation_id: &str,
    granter_id: Uuid,
    grantee_id: Uuid,
) -> Result<bool, DbError> {
    todo!()
}

pub async fn set_call_consent(
    cx: &Cx,
    conversation_id: &str,
    granter_id: Uuid,
    grantee_id: Uuid,
    allow: bool,
    copy_version: &str,
) -> Result<(), DbError> {
    todo!()
}

pub async fn call_limit_refusal(
    cx: &Cx,
    caller_id: Uuid,
    callee_id: Uuid,
    now: DbTime,
) -> Result<Option<Refusal>, DbError> {
    todo!()
}

pub const CALL_CONSENT_COPY_VERSION: &str = "allow-calls-v1";
pub const CALL_CONSENT_IMPLIED_VERSION: &str = "implied-by-request-v1";
