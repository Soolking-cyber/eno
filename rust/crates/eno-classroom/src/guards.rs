//! `src/lib/classroom/guards.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.

use crate::avatar::ClassroomTeacher;
use crate::tutors::Tutor;
use eno_db::Db;
use eno_guard::ApiError;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Open {}

pub async fn require_teacher(
    db: &Db,
    profile_id: Uuid,
    open: Open,
) -> Result<ClassroomTeacher, ApiError> {
    todo!()
}

pub async fn require_default_tutor(db: &Db, teacher_id: &str) -> Result<Tutor, ApiError> {
    todo!()
}
