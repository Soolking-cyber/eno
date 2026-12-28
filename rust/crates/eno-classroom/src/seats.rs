//! `src/lib/classroom/seats.ts`; unit `area:classroom#4`, note `area-classroom-4.md`.

use crate::constants::Level;
use crate::constants::Strictness;
use eno_base::publish_guard::PublishBlockCode;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use serde_json::Map;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct EnrollmentRow {}

#[derive(Clone, Debug)]
pub struct RosterSeat {
    pub id: String,
    pub status: String,
    pub seat_name: String,
    pub tutor: Value,
    pub progress: SeatProgress,
    pub minutes_this_week: f64,
    pub minutes_target: f64,
    pub settings: SeatSettings,
    pub learner: Option<Value>,
    pub invite: Option<Value>,
    pub last_practice_at: Option<String>,
    pub sessions_this_week: f64,
    pub unseen_reports: f64,
}

#[derive(Clone, Debug)]
pub struct SeatSettings {
    pub seat_name: String,
    pub level: Level,
    pub session_minutes: i32,
    pub sessions_per_week: i32,
    pub strictness: Strictness,
    pub focus_note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SeatRefusal {
    SeatNameRequired,
    BadRequest,
    Publish(PublishBlockCode),
}

pub fn validate_seat_settings(
    raw: &Map<String, Value>,
    current: Option<&SeatSettings>,
) -> Result<SeatSettings, SeatRefusal> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct NewInvite {
    pub invite_code: String,
    pub invite_expires_at: DbTime,
}

pub fn new_invite(now: DbTime) -> NewInvite {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatProgress {
    NotStarted,
    OnTrack,
    Behind,
    Inactive,
    Paused,
}

pub fn progress_of(
    status: &str,
    last_spoke_at: Option<DbTime>,
    sessions_this_week: i64,
    sessions_per_week: i32,
    now: DbTime,
) -> SeatProgress {
    todo!()
}

pub async fn list_seats(
    db: &Db,
    teacher_profile_id: &str,
    now: DbTime,
) -> Result<Vec<RosterSeat>, DbError> {
    todo!()
}

pub fn settings_of(row: &EnrollmentRow) -> SeatSettings {
    todo!()
}

pub async fn seat_of_teacher(
    db: &Db,
    seat_id: &str,
    teacher_profile_id: &str,
) -> Result<Option<EnrollmentRow>, DbError> {
    todo!()
}
