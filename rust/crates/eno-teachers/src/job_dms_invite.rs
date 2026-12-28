//! `src/lib/teachers/job-dms/invite.ts`; unit `area:cron-job-dms-invite#1`, note `area-cron-job-dms-invite-1.md`.

use eno_db::Db;
use eno_db::DbError;
use uuid::Uuid;

pub const INVITE_TYPE: &str = "teacher_jobs_invite";

pub const INVITE_URL: &str = "/teachers/job-messages";

pub const INVITE_MAX_PER_RUN: usize = 200;

pub fn invite_is_quiet(now_ms: i64) -> bool {
    todo!()
}

pub async fn count_invite_candidates(db: &Db) -> Result<i64, DbError> {
    todo!()
}

pub async fn load_invite_candidates(db: &Db, take: i64) -> Result<Vec<Uuid>, DbError> {
    todo!()
}

pub async fn claim_and_invite(db: &Db, profile: Uuid) -> Result<bool, DbError> {
    todo!()
}
