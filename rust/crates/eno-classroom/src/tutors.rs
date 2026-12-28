//! `src/lib/classroom/tutors.ts`; unit `shared:lib/classroom#8`, note `shared-lib_classroom-8.md`.

use eno_db::Tx;

use eno_core::cx::Cx;

use crate::avatar::AvatarInput;
use eno_core::cx::Error;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Tutor {}

pub fn teacher_lock(tp: &str) -> String {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn archive_tutor(
    cx: &Cx,
    teacher_profile_id: &str,
    tutor_id: &str,
) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn background_of_teacher(
    cx: &Cx,
    background_id: &str,
    teacher_profile_id: &str,
) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn create_tutor(
    cx: &Cx,
    teacher_profile_id: &str,
    v: &AvatarInput,
) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn default_tutor(
    cx: &Cx,
    teacher_profile_id: &str,
    tx: &mut Tx<'_>,
) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn likeness_tutor(cx: &Cx, teacher_profile_id: &str) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn list_tutors(cx: &Cx, teacher_profile_id: &str) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub fn tutor_defaults(teacher: &Value) -> Value {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn tutor_of_teacher(
    cx: &Cx,
    tutor_id: &Value,
    teacher_profile_id: &str,
    tx: &mut Tx<'_>,
) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn update_tutor(
    cx: &Cx,
    teacher_profile_id: &str,
    tutor_id: &str,
    v: &AvatarInput,
) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub fn with_listed_voice(saved: &Value, nationality: &str) -> Value {
    todo!()
}
