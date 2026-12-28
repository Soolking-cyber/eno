//! `src/lib/classroom/config.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.

use eno_db::Db;
use eno_db::DbError;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassroomConfig {
    pub mode: Value,
    pub cohort: HashSet<String>,
    pub day_minutes: f64,
    pub month_minutes: f64,
    pub teacher_month_minutes: f64,
    pub spatius_children_ok: bool,
    pub read_ok: bool,
    pub swept_ok: bool,
}

pub async fn read_classroom_config(db: &Db) -> Arc<ClassroomConfig> {
    todo!()
}

pub fn reset_classroom_config_cache() {
    todo!()
}

pub async fn classroom_open_for(
    db: &Db,
    teacher_account_id: &str,
    fresh: bool,
) -> Result<(bool, Arc<ClassroomConfig>), DbError> {
    todo!()
}

pub async fn stamp_classroom_sweep(db: &Db) -> Result<(), DbError> {
    todo!()
}

pub async fn classroom_sweep_is_fresh(db: &Db) -> bool {
    todo!()
}
