//! `src/lib/classroom/join.ts`; unit `area:classroom#3`, note `area-classroom-3.md`.

use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_guard::ApiError;
use serde_json::Map;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct JoinAccount {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct InvitePreview {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    SelfLearner,
    Child,
}

pub async fn invite_preview(
    db: &Db,
    raw: &str,
    now: DbTime,
) -> Result<Option<InvitePreview>, DbError> {
    todo!()
}

#[derive(Clone, Debug, PartialEq)]
pub enum JoinWho {
    SelfLearner,
    Child {
        display_name: String,
        birth_year: f64,
    },
    Existing {
        learner_id: String,
        guardian: bool,
        adult: bool,
    },
}

#[derive(Clone, Debug)]
pub struct JoinBody {
    pub who: JoinWho,
    pub assent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinError {
    BadRequest,
    NoticeChanged,
}

pub fn parse_join(raw: &Map<String, Value>) -> Result<JoinBody, JoinError> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct Claimed {
    pub seat_id: String,
    pub learner_id: String,
    pub onboarded: bool,
}

pub async fn claim_seat(
    db: &Db,
    raw: &str,
    account: &JoinAccount,
    req: JoinBody,
    now: DbTime,
) -> Result<Claimed, ApiError> {
    todo!()
}
