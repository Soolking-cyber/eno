//! `src/lib/teachers/publish.ts`; unit `shared:lib/teachers#9`, note `shared-lib_teachers-9.md`.

use eno_core::cx::Cx;

use eno_core::cx::Error;
use eno_db::DbTime;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TeacherVideoStoreError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TeacherVideoConflictError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TeacherValidationError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TeacherReviewSeatError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TeacherProfileChangedError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TeacherPhotoCheckUnavailableError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TeacherNoticeChangedError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TeacherNoGoalError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TeacherIdentityMarkConflictError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TeacherCoverConflictError {}

/// Signed from the TypeScript: the note does not name it.
pub async fn delete_teacher_profile(cx: &Cx, profile_id: &str) -> Result<bool, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn delete_teacher_video(
    cx: &Cx,
    profile_id: &str,
    base: Option<f64>,
    expect_teacher_profile_id: &str,
) -> Result<Option<Value>, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub fn is_legacy_cover_body(raw: &Value) -> bool {
    todo!()
}

/// One opt-in's switch and its evidence.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OptIn {
    pub on: bool,
    pub at: Option<DbTime>,
    pub version: Option<String>,
    pub withdrawn_at: Option<DbTime>,
}

/// Signed as in the unfinished file of its unit, `shared:lib/teachers#9`.
#[must_use]
pub fn opt_in_writes(on: bool, stored: Option<&OptIn>, now: DbTime) -> OptIn {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn save_teacher_cover(
    cx: &Cx,
    profile_id: &str,
    raw: &Value,
) -> Result<Option<Value>, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn save_teacher_identity_mark(
    cx: &Cx,
    profile_id: &str,
    req: &Value,
) -> Result<Option<Value>, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn save_teacher_profile(
    cx: &Cx,
    profile: &Value,
    raw: &Value,
    opts: &Value,
) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn set_teacher_status(cx: &Cx, profile_id: &str, status: &str) -> Result<bool, Error> {
    todo!()
}
