//! `src/lib/classroom/plans.ts`; unit `shared:lib/classroom#4`, note `shared-lib_classroom-4.md`.
//!
//! Others also import `DRILL_RE`.

use eno_db::DbTime;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct FirstPlan {}

#[derive(Clone, Debug)]
pub struct PlanFocus {
    pub goals: Vec<String>,
    pub focus_words: Vec<String>,
    pub recycle: Vec<String>,
    pub drill: Vec<String>,
}

pub fn speakable(value: &str) -> String {
    todo!()
}

pub fn parse_focus(value: &Value) -> PlanFocus {
    todo!()
}

pub fn clean_brief(value: &Value) -> String {
    todo!()
}

pub fn first_plan(level: &str, greeting: &str, avatar_name: &str) -> FirstPlan {
    todo!()
}

#[derive(Clone, Debug)]
pub struct PlanRow {
    pub id: String,
    pub source: String,
    pub status: String,
    pub brief: String,
    pub focus: Value,
    pub opening_line: String,
    pub updated_at: DbTime,
    pub from_session_id: Option<String>,
}

pub fn pick_plan(value: &[PlanRow]) -> Option<&PlanRow> {
    todo!()
}
