//! `src/lib/classroom/report.ts`; unit `area:classroom#3`, note `area-classroom-3.md`.

use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_guard::ApiError;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Celebration {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scores {
    pub pronunciation: Option<f64>,
    pub fluency: Option<f64>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Report {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ViewedSession {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viewer {
    Learner,
    Teacher,
    Tester,
}

pub async fn session_for_viewer(
    db: &Db,
    session_id: &str,
    account: Uuid,
) -> Result<(ViewedSession, Viewer), ApiError> {
    todo!()
}

pub fn report_for(s: &ViewedSession, viewer: Viewer) -> Report {
    todo!()
}

pub async fn previous_scores(db: &Db, s: &ViewedSession) -> Result<Option<Scores>, DbError> {
    todo!()
}

pub async fn celebration_for(
    db: &Db,
    s: &ViewedSession,
    viewer: Viewer,
    talk_seconds: i64,
    now: DbTime,
) -> Result<Option<Celebration>, DbError> {
    todo!()
}
