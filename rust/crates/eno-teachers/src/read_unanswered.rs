//! `src/lib/teachers/read-unanswered.ts`; unit `area:cron-reply-reminders#1`, note `area-cron-reply-reminders-1.md`.

use crate::message_emails::EmailState;
use crate::message_emails::ThreadLedger;
use crate::message_emails::Times;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_db::Tx;
use std::collections::HashMap;
use std::collections::HashSet;
use uuid::Uuid;

pub const AFTER_MS: i64 = 172_800_000;

pub const NOT_SEEN_FOR_MS: i64 = 10_800_000;

pub const MAX_THREADS: i64 = 5000;

pub fn read_kind(at: DbTime) -> String {
    todo!()
}

#[derive(Clone, Debug)]
pub struct ReadThread {
    pub conversation_id: String,
    pub person: Uuid,
    pub message_at: DbTime,
    pub row: Option<ThreadLedger>,
}

#[derive(Clone, Debug)]
pub struct DueRead {
    pub conversation_id: String,
    pub message_at: DbTime,
    pub prev: Option<ThreadLedger>,
}

#[derive(Clone, Debug)]
pub struct PlannedReadEmail {
    pub person: Uuid,
    pub due: Vec<DueRead>,
    pub had_state: bool,
    pub prev_last_email_at: Option<DbTime>,
}

#[derive(Clone, Debug)]
pub struct Recheck<'a> {
    pub ids: &'a [String],
    pub seller: Uuid,
}

pub async fn load_read_threads(
    conn: &mut Tx<'_>,
    now: i64,
    only: Option<Recheck<'_>>,
    blocked: Option<&HashSet<String>>,
) -> Result<Vec<ReadThread>, DbError> {
    todo!()
}

pub fn read_thread_due(t: &ReadThread, now: i64) -> bool {
    todo!()
}

pub fn plan_read_emails(
    t: &[ReadThread],
    states: &HashMap<Uuid, EmailState>,
    times: &Times,
    now: i64,
) -> Vec<PlannedReadEmail> {
    todo!()
}

pub async fn claim_read_email(
    db: &Db,
    e: &PlannedReadEmail,
    at: DbTime,
) -> Result<Option<Vec<DueRead>>, DbError> {
    todo!()
}
