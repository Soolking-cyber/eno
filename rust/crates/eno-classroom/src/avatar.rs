//! `src/lib/classroom/avatar.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.
//!
//! Others also import `AVATAR_SELECT`.

use crate::persona::Traits;
use eno_db::Db;
use eno_db::DbError;
use serde_json::Map;
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct AvatarInput {
    pub name: String,
    pub best_for: String,
    pub background_id: Option<String>,
    pub own_voice: Option<bool>,
    pub own_voice_id: Option<String>,
    pub persona: String,
    pub greeting: String,
    pub traits: Traits,
    pub voice: String,
    pub look: Value,
    pub library_avatar_id: Option<String>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ClassroomTeacher {}

pub async fn teacher_for_classroom(
    db: &Db,
    profile_id: Uuid,
) -> Result<Option<ClassroomTeacher>, DbError> {
    todo!()
}

pub fn validate_avatar(
    raw: &Map<String, Value>,
    custom_status: &str,
) -> Result<AvatarInput, &'static str> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct AvatarRow {}

/// Signed from the TypeScript: the note does not name it.
pub fn avatar_data(v: &AvatarInput) -> Value {
    todo!()
}
