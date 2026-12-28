//! `src/lib/fb-import/jobs.ts`; unit `shared:lib/fb-import#1`, note `shared-lib_fb-import-1.md`.

use crate::cx::Cx;

use crate::fb_import_shared::ReportedItem;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JobEnd {
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "not_found")]
    NotFound,
    #[serde(rename = "unavailable")]
    Unavailable,
    #[serde(rename = "error")]
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimedJob {
    pub job_id: String,
    pub lease_id: String,
    pub name: String,
    pub picture_shas: Vec<String>,
    pub max_items: f64,
    pub known: Vec<String>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Active {}

pub async fn create_import_job(
    db: &Db,
    profile_id: &str,
    fb_name: &str,
    value: &[String],
) -> Result<Result<String, Active>, DbError> {
    todo!()
}

pub async fn claim_import_job(db: &Db, now: DbTime) -> Result<Option<ClaimedJob>, DbError> {
    todo!()
}

pub async fn add_reported_items(
    cx: &Cx,
    job_id: &str,
    lease_id: &str,
    items: &[ReportedItem],
    now: DbTime,
) -> Result<bool, DbError> {
    todo!()
}

pub async fn end_import_job(
    cx: &Cx,
    job_id: &str,
    lease_id: &str,
    end: &JobEnd,
    now: DbTime,
) -> Result<bool, DbError> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct Swept {
    pub timed_out: i64,
    pub deleted: i64,
    pub unstuck: i64,
}

pub async fn sweep_import_jobs(db: &Db, now: DbTime) -> Result<Swept, DbError> {
    todo!()
}
