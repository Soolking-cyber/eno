//! `src/lib/teachers/job-dms/run.ts`; unit `shared:lib/teachers/job-dms#4`, note `shared-lib_teachers_job-dms-4.md`.

use crate::job_dms_extract::RuleFacts;
use crate::job_dms_gates::MatchTeacher;
use eno_base::teachers_job_dms_constants::JobDmsMode;
use eno_core::cx::Error;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use serde::Serialize;
use std::collections::HashMap;
use std::collections::HashSet;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Job {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ListingRow {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Plan {}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostRow {
    pub id: String,
    pub source: String,
    pub external_key: String,
    pub source_name: String,
    pub title: Option<String>,
    pub url: Option<String>,
    pub apply_text: Option<String>,
    pub posted_at: Option<DbTime>,
    pub received_at: DbTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    Quiet,
    Ceiling,
    NoOperator,
    Busy,
    LockError,
    Deadline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    Shadow,
    Live,
    Dry,
}

#[derive(Clone, Debug)]
pub struct RunResult {
    pub mode: RunMode,
    pub stops: u32,
    pub read: u32,
    pub ready: u32,
    pub held: u32,
    pub dropped: u32,
    pub expired: u32,
    pub teachers: u32,
    pub sent: u32,
    pub shadow: u32,
    pub skipped: u32,
    pub failed: u32,
    pub paused: Option<u32>,
    pub lapsed: Option<u64>,
    pub enrolled: Option<u64>,
    pub stopped: Option<Stopped>,
}

pub async fn read_mode(db: &Db) -> JobDmsMode {
    todo!()
}

pub fn is_quiet(now_ms: i64) -> bool {
    todo!()
}

#[derive(Clone, Debug)]
pub struct Stops {
    pub n: u32,
    pub pending: HashSet<String>,
    pub failed: u32,
    pub paused: u32,
    pub lapsed: u64,
}

pub async fn process_stops(db: &Db, operator_id: &str, now: DbTime) -> Result<Stops, Error> {
    todo!()
}

pub fn text_sig(text: &str) -> String {
    todo!()
}

pub const PURGED_TEXT: &str = "[deleted]";

pub async fn purge_job_posts(db: &Db, now: DbTime) -> Result<(), Error> {
    todo!()
}

pub fn job_from_post(p: &PostRow, f: Option<&RuleFacts>) -> Option<Job> {
    todo!()
}

pub fn job_from_listing(l: &ListingRow) -> Option<Job> {
    todo!()
}

pub fn plan_for(
    t: &MatchTeacher,
    jobs: &[Job],
    offered: &HashSet<String>,
    emailed: &HashSet<String>,
    now: DbTime,
    linkedin_ids: &HashMap<String, Vec<String>>,
) -> Plan {
    todo!()
}

#[derive(Clone)]
pub struct RunLock {
    pub token: String,
}

/// Its secret must not reach a log.
impl std::fmt::Debug for RunLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunLock").finish_non_exhaustive()
    }
}

impl RunLock {
    pub async fn release(self, db: &Db) {
        todo!()
    }
}

pub async fn take_job_dms_run_lock(db: &Db, now: DbTime) -> Result<Option<RunLock>, DbError> {
    todo!()
}

pub async fn run_job_dms(db: Db, dry_run: bool, now: Option<DbTime>) -> Result<RunResult, Error> {
    todo!()
}
