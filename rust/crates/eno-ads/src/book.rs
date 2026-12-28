//! `src/lib/ads/book.ts`; unit `shared:lib/ads#2`, note `shared-lib_ads-2.md`.
//!
//! Others also import `AD_EXCLUDED_SUBCATEGORIES`.

use crate::x402_config::X402Config;
use crate::x402_wire::SettlementResponse;
use eno_core::cx::Cx;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_db::LockKey;
use serde_json::Value;
use std::borrow::Cow;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AdStats {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Swept {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct BookRequest {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ReconcileOptions {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AdCreativeRef {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AdListing {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct FeedError {}

pub const AD_CREATIVE_MAX_HOURS: u32 = 168;

#[derive(Clone, Debug)]
pub struct AdRow {}

#[derive(Clone, Debug, PartialEq)]
pub enum AdTarget {
    Listing(String),
    Creative(String),
}

#[derive(Clone, Debug)]
pub struct Refusal {
    pub status: u16,
    pub code: &'static str,
    pub message: Cow<'static, str>,
}

#[derive(Clone, Debug)]
pub enum BookResult {
    Booked {
        ad: AdRow,
        settlement: Settlement,
        replay: bool,
    },
    Pending {
        ad: AdRow,
    },
    PaymentInvalid {
        reason: String,
    },
    PaymentFailed {
        reason: String,
        settlement: Option<Settlement>,
    },
    Refused(Refusal),
    Unavailable {
        message: &'static str,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Settlement {
    Fresh(SettlementResponse),
    Stored(Value),
}

#[derive(Debug)]
pub enum AdError {
    Db(DbError),
    Feed(FeedError),
    Other(String),
}

pub fn ad_lock_key(t: &AdTarget) -> LockKey {
    todo!()
}

pub async fn check_ad_listing(
    cx: &Cx,
    listing_id: &str,
    seller_id: &str,
) -> Result<Result<AdListing, Refusal>, AdError> {
    todo!()
}

pub async fn check_ad_creative(
    cx: &Cx,
    creative_id: &str,
    seller_id: &str,
) -> Result<Result<AdCreativeRef, Refusal>, AdError> {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    OpenX402,
    Bank,
}

#[derive(Clone, Debug)]
pub struct Paid {
    pub tx_hash: Option<String>,
    pub settlement: Option<Value>,
    pub payload: Option<Value>,
}

pub async fn activate_row(
    db: &Db,
    id: &str,
    from: From,
    paid: impl FnOnce(&Value) -> Paid + Send + 'static,
    at: Option<DbTime>,
) -> Result<(AdRow, bool), DbError> {
    todo!()
}

pub async fn reconcile_ad(
    cx: &Cx,
    cfg: &X402Config,
    ad: AdRow,
    now: DbTime,
    resettle: bool,
) -> Result<AdRow, DbError> {
    todo!()
}

pub async fn reconcile_open_ads(
    cx: &Cx,
    cfg: &X402Config,
    o: ReconcileOptions,
) -> Result<Swept, DbError> {
    todo!()
}

pub async fn book_ad(cx: &Cx, p: BookRequest) -> Result<BookResult, AdError> {
    todo!()
}

pub async fn shop_ads(
    cx: &Cx,
    seller_id: &str,
    limit: i64,
    cfg: Option<&X402Config>,
) -> Result<Vec<AdStats>, DbError> {
    todo!()
}
