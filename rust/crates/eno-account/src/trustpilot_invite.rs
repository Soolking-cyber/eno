//! `src/lib/trustpilot-invite.ts`; unit `area:cron-trustpilot-invite#1`, note `area-cron-trustpilot-invite-1.md`.

use eno_db::Db;
use eno_db::DbError;

pub const INVITE_TYPE: &str = "trustpilot_invite";

pub const RECORD_TYPE: &str = "trustpilot_invited";

pub const STARTS_AT_SQL: &str = "2026-11-16 17:00:00.000";

pub const MAX_PER_RUN: i32 = 200;

pub async fn count_trustpilot_invites(db: &Db, excluded: &[String]) -> Result<i64, DbError> {
    todo!()
}

pub async fn send_trustpilot_invites(db: &Db, excluded: &[String]) -> Result<u64, DbError> {
    todo!()
}
