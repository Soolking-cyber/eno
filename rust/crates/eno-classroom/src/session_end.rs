//! `src/lib/classroom/session-end.ts`; unit `area:classroom#4`, note `area-classroom-4.md`.

use eno_core::cx::Cx;
use eno_guard::ApiError;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndBy {
    Learner,
    Time,
}

pub async fn end_session(
    app: &Cx,
    session_id: &str,
    account_id: Uuid,
    by: EndBy,
) -> Result<bool, ApiError> {
    todo!()
}
