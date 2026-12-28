//! `src/lib/teachers/zalo-invite.ts`; unit `area:cron-cover-zalo-invite#1`, note `area-cron-cover-zalo-invite-1.md`.

use eno_core::cx::Error;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Candidate {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteRun {
    pub dry_run: bool,
    pub eligible: f64,
    pub chat: f64,
    pub bell: f64,
    pub paused: f64,
    pub held: f64,
    pub failed: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct JobDmConsent {}

pub const MAX_PER_RUN: u32 = 200;

pub const PAGE: i64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvitePlan {
    Chat,
    Bell,
    Paused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendResult {
    Chat,
    Bell,
    Paused,
    Held,
    Gone,
}

pub fn plan_of(
    consent: Option<&JobDmConsent>,
    live: bool,
    unanswered: i32,
    sent_today: bool,
) -> InvitePlan {
    todo!()
}

pub async fn load_candidates(
    db: &Db,
    take: i64,
    seen: &[String],
) -> Result<Vec<Candidate>, DbError> {
    todo!()
}

pub async fn invite_in_chat(
    db: &Db,
    c: &Candidate,
    operator: Uuid,
    replies_read_at: DbTime,
    now: DbTime,
) -> Result<SendResult, Error> {
    todo!()
}

pub async fn invite_by_bell(
    db: &Db,
    c: &Candidate,
    replies_read_at: DbTime,
    now: DbTime,
) -> Result<SendResult, DbError> {
    todo!()
}

pub async fn run_cover_zalo_invite(
    db: &Db,
    dry_run: bool,
    now: Option<DbTime>,
) -> Result<InviteRun, Error> {
    todo!()
}
