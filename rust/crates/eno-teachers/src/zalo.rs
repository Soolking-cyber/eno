//! `src/lib/teachers/zalo.ts`; unit `shared:lib/teachers#11`, note `shared-lib_teachers-11.md`.

use eno_base::teachers_constants::TeacherDmNext;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_db::Tx;
use serde_json::Value;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ZaloNoticeChangedError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ZaloInvalidError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ZaloChangedError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct WithdrawZalo {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZaloTier {
    School,
    Verified,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZaloReason {
    BusinessOnly,
    Suspended,
    Revoked,
    Limit,
    Pool,
    TeacherCap,
    Busy,
}

#[derive(Clone, Debug)]
pub struct ZaloStanding {
    pub available: bool,
    pub revealed: bool,
    pub tier: ZaloTier,
    pub limit: i64,
    pub used: i64,
    pub remaining: i64,
    pub reset_at: String,
    pub reason: Option<ZaloReason>,
    pub next: Option<TeacherDmNext>,
}

#[derive(Clone, Debug)]
pub struct CoverZaloState {}

#[derive(Debug)]
pub enum SaveZaloError {
    NoticeChanged,
    Changed,
    InvalidZalo,
    CoverOff,
    Db(DbError),
}

#[derive(Clone, Debug)]
pub enum RevealResult {
    Ok {
        zalo: String,
        href: String,
        standing: ZaloStanding,
    },
    /// The note gives no type for `reason`.
    Refused {
        reason: ZaloReason,
        standing: ZaloStanding,
    },
}

#[derive(Clone, Debug)]
pub struct SweepZalo {
    pub pool_keys_erased: u64,
    pub counts_deleted: u64,
    pub numbers_deleted: u64,
}

#[derive(Clone, Debug)]
pub struct RevealSlots();

pub async fn read_cover_zalo(db: &Db, profile: Uuid) -> Result<CoverZaloState, DbError> {
    todo!()
}

pub async fn save_cover_zalo(
    db: &Db,
    profile: Uuid,
    raw: &Value,
    actor_ip: Option<&str>,
) -> Result<CoverZaloState, SaveZaloError> {
    todo!()
}

pub async fn withdraw_zalo_for_cover_off(
    tx: &mut Tx<'_>,
    a: WithdrawZalo,
) -> Result<bool, DbError> {
    todo!()
}

pub async fn zalo_standing(
    db: &Db,
    viewer: Uuid,
    listing_id: &str,
    ip: Option<&str>,
    now: DbTime,
) -> Result<ZaloStanding, DbError> {
    todo!()
}

pub async fn reveal_zalo(
    db: &Db,
    slots: &RevealSlots,
    viewer: Uuid,
    listing_id: &str,
    ip: Option<&str>,
    now: DbTime,
) -> Result<Option<RevealResult>, DbError> {
    todo!()
}

pub async fn sweep_zalo(db: &Db, now: DbTime) -> Result<SweepZalo, DbError> {
    todo!()
}
