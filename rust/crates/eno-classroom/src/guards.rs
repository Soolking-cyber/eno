//! `src/lib/classroom/guards.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.
//!
//! What every route of a teacher asks first: is this account a teacher, and is the classroom open for them. ⛔ Asked on the server for each
//! write; what the page believes is a hint.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::http::StatusCode;
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError};
use eno_guard::{ApiError, code};
use uuid::Uuid;

use crate::avatar::{ClassroomTeacher, teacher_for_classroom};
use crate::config::classroom_open_for;
use crate::tutors::{Tutor, default_tutor};

/// Must the classroom be open for the teacher?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    /// The switch, at most 30 seconds old, has to say so.
    Checked,
    /// Reading and tidying up are never switched off.
    Any,
}

fn fault(error: DbError) -> ApiError {
    Error::from(error).into()
}

/// The teacher behind an account.
///
/// # Errors
/// 403 `teacher_profile_required`, 403 `classroom_closed`, or the database.
pub async fn require_teacher(
    cx: &Cx,
    profile_id: Uuid,
    open: Open,
) -> Result<ClassroomTeacher, ApiError> {
    let refused = |code| ApiError::new(code, StatusCode::FORBIDDEN);
    let teacher = teacher_for_classroom(&cx.db, profile_id).await;
    let teacher = teacher
        .map_err(fault)?
        .ok_or(refused(code!("teacher_profile_required")))?;
    if open == Open::Checked {
        let (is_open, _) = classroom_open_for(cx, profile_id, false)
            .await
            .map_err(fault)?;
        if !is_open {
            return Err(refused(code!("classroom_closed")));
        }
    }
    Ok(teacher)
}

/// The teacher's oldest tutor that is not archived: without a tutor there is no class yet.
///
/// # Errors
/// 409 `avatar_required`, or the database.
pub async fn require_default_tutor(db: &Db, teacher_id: &str) -> Result<Tutor, ApiError> {
    let tutor = default_tutor(db, teacher_id).await.map_err(fault)?;
    tutor.ok_or(ApiError::new(
        code!("avatar_required"),
        StatusCode::CONFLICT,
    ))
}
