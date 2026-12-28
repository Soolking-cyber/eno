//! `src/lib/classroom/own-voice.ts`; unit `shared:lib/classroom#4`, note `shared-lib_classroom-4.md`.
//!
//! Others also import `MAX_RECORDING_BYTES`.

use crate::voices::TutorVoice;
use axum::body::Bytes;
use eno_core::cx::Cx;
use eno_core::cx::Error;
use eno_db::Db;
use eno_db::DbTime;
use eno_guard::ApiError;
use serde_json::Value;
use std::time::Duration;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ReconcileResult {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Pending {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Teacher {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct VoiceView {}

pub async fn voice_open_for(db: &Db, profile_id: &str) -> Result<bool, Error> {
    todo!()
}

pub async fn voice_view(app: &Cx, teacher_id: Uuid, now: DbTime) -> Result<VoiceView, Error> {
    todo!()
}

pub async fn issue_script(cx: &Cx, teacher_profile_id: &str, now: DbTime) {
    todo!()
}

pub async fn submit_recording(
    app: &Cx,
    teacher_id: Uuid,
    profile_id: Uuid,
    row_id: &str,
    wav: Bytes,
    version: &str,
    own_voice: bool,
    now: DbTime,
    wait: Duration,
) -> Result<VoiceView, ApiError> {
    todo!()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeletedBy {
    Teacher,
    /// The note gives no type for `actor`.
    Admin {
        actor: String,
    },
}

pub async fn delete_own_voice(
    app: &Cx,
    teacher_id: Uuid,
    account_id: &str,
    by: DeletedBy,
) -> Result<bool, Error> {
    todo!()
}

pub async fn ready_voice_id(db: &Db, teacher_id: Uuid) -> Result<Option<String>, Error> {
    todo!()
}

pub async fn tutor_voice(
    db: &Db,
    voice: &str,
    own_voice_id: Option<&str>,
    teacher_id: Uuid,
) -> TutorVoice {
    todo!()
}

pub async fn reconcile_voices(
    cx: &Cx,
    now: DbTime,
    budget_ms: &Value,
) -> Result<ReconcileResult, Error> {
    todo!()
}

pub async fn pending_voice_deletions(db: &Db) -> Result<Pending, Error> {
    todo!()
}
