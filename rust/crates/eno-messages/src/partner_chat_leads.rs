//! `src/lib/partner-chat-leads.ts`; unit `area:partner-inbox#1`, note `area-partner-inbox-1.md`.

use axum::http::HeaderMap;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct LeadShop {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct LeadListing {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct LeadBuyer {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct BlockedPair {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct LeadsPage {}

#[derive(Clone)]
pub struct ReachToken(pub [u8; 32]);

/// It holds a secret, which may not reach a log.
impl std::fmt::Debug for ReachToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReachToken").finish_non_exhaustive()
    }
}

pub fn bearer(headers: &HeaderMap) -> &[u8] {
    todo!()
}

pub const MAX_PAGE: i64 = 200;

pub const QUIET_DAYS: i32 = 30;

pub fn notice_from() -> DbTime {
    todo!()
}

pub async fn partner_leads_after(
    db: &Db,
    after: DbTime,
    after_id: &str,
    limit: f64,
) -> Result<LeadsPage, DbError> {
    todo!()
}

pub async fn gone_buyers(db: &Db, ids: &[String]) -> Result<Vec<String>, DbError> {
    todo!()
}

pub async fn blocked_pairs(db: &Db, ids: &[String]) -> Result<Vec<BlockedPair>, DbError> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct PartnerLead {
    pub conversation_id: String,
    pub first_at: String,
    pub shop: LeadShop,
    pub buyer: LeadBuyer,
    pub listing: Option<LeadListing>,
}
