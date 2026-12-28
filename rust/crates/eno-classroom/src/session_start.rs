//! `src/lib/classroom/session-start.ts`; unit `area:classroom#4`, note `area-classroom-4.md`.

use crate::limits::AgeBand;
use crate::pace::VoicePace;
use crate::plans::PlanFocus;
use crate::refusal::NextAtRefusal;
use eno_core::cx::Cx;
use eno_db::DbError;
use eno_db::DbTime;
use eno_guard::ApiError;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct SessionPlan {
    pub brief: String,
    pub focus: PlanFocus,
    pub opening_line: String,
    pub plan_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StartedSession {
    pub id: String,
    pub ends_at: String,
    pub mode: String,
    pub resumed: bool,
    pub avatar: Value,
    pub learner_name: String,
    pub band: AgeBand,
    pub opening: Value,
    pub pace: VoicePace,
    pub paces: Vec<VoicePace>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FacePreview {
    pub avatar_id: String,
    pub app_id: String,
    pub region: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StartTarget {
    Seat(String),
    Test { tutor_id: Option<String> },
}

#[derive(Clone, Debug)]
pub enum StartError {
    Api(ApiError),
    NextAt(NextAtRefusal),
}

pub async fn face_preview(
    app: &Cx,
    account_id: Uuid,
    target: &StartTarget,
    now: DbTime,
) -> Result<Option<FacePreview>, DbError> {
    todo!()
}

pub async fn warm_opening(app: Cx, account_id: Uuid, target: StartTarget, now: DbTime) {
    todo!()
}

pub async fn start_learner_session(
    app: &Cx,
    seat_id: &str,
    account_id: Uuid,
    now: DbTime,
) -> Result<StartedSession, StartError> {
    todo!()
}

pub async fn start_teacher_test(
    app: &Cx,
    account_id: Uuid,
    tutor_id: Option<&str>,
    now: DbTime,
) -> Result<StartedSession, StartError> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct Opening {
    pub text: String,
    pub expect: Option<String>,
}

pub fn opening_of(plan: &SessionPlan, avatar_name: &str) -> Opening {
    todo!()
}

pub const STAFF_TEST_MINUTES: i32 = 20;
