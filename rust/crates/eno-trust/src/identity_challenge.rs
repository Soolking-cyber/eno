//! `src/lib/identity/challenge.ts`; unit `area:seller#1`, note `area-seller-1.md`.

use crate::compliance_declaration::Affirmed;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use uuid::Uuid;

#[derive(Clone, PartialEq)]
pub enum Issued {
    Ok { code: String, expires_at: DbTime },
    Cooldown { retry_after_sec: i64 },
}

/// It names a person or holds a secret: neither may reach a log.
impl std::fmt::Debug for Issued {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Issued").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChallengeRefusal {
    NoChallenge,
    Expired,
    Mismatch,
}

#[derive(Clone)]
pub struct Spent {
    pub code: String,
    pub declaration: Option<Affirmed>,
}

/// It names a person or holds a secret: neither may reach a log.
impl std::fmt::Debug for Spent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spent").finish_non_exhaustive()
    }
}

pub async fn issue_challenge(
    db: &Db,
    profile: Uuid,
    d: &Affirmed,
    now: DbTime,
) -> Result<Issued, DbError> {
    todo!()
}

pub async fn consume_challenge(
    db: &Db,
    profile: Uuid,
    submitted: &str,
    now: DbTime,
) -> Result<Result<Spent, ChallengeRefusal>, DbError> {
    todo!()
}

pub async fn has_live_challenge(db: &Db, profile: Uuid, now: DbTime) -> Result<bool, DbError> {
    todo!()
}
