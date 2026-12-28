//! `src/lib/ads/bank.ts`; unit `shared:lib/ads#1`, note `shared-lib_ads-1.md`.

use crate::bank_config::BankConfig;
use crate::bank_periods::BankPeriod;
use crate::book::AdError;
use crate::book::AdRow;
use crate::book::Paid;
use eno_core::cx::Cx;
use eno_db::DbError;
use eno_db::DbTime;
use serde::Serialize;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq)]
pub struct AdminBankOrder {
    pub id: String,
    pub reference: String,
    pub status: BankOrderStatus,
    pub kind: String,
    pub target: Option<String>,
    pub target_id: String,
    pub seller_id: String,
    pub shop: Option<String>,
    pub period: BankPeriod,
    pub amount_vnd: f64,
    pub created_at: DbTime,
    pub expires_at: DbTime,
    pub payer_paid_at: Option<DbTime>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct EligibleListing {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct OrderRefusalCode {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankOrderStatus {
    AwaitingTransfer,
    Expired,
    Cancelled,
    Active,
    Review,
}

#[derive(Clone, Debug, Serialize)]
pub struct BankOrderView {}

#[derive(Clone, Debug, Serialize)]
pub struct ShopOrder {}

pub fn payable(ad: &AdRow) -> bool {
    todo!()
}

pub fn order_status(ad: &AdRow, now: DbTime) -> BankOrderStatus {
    todo!()
}

pub fn order_view(ad: &AdRow, now: DbTime, cfg: Option<&BankConfig>) -> BankOrderView {
    todo!()
}

#[derive(Clone, Debug)]
pub struct NewOrder<'a> {
    pub seller_id: Option<&'a str>,
    pub profile_id: Uuid,
    pub kind: Option<&'a str>,
    pub listing_id: Option<&'a str>,
    pub creative_id: Option<&'a str>,
    pub period: Option<&'a str>,
    pub ucp_checkout: Option<&'a str>,
    pub now: DbTime,
}

#[derive(Clone, Debug)]
pub struct OrderRefusal {
    pub status: u16,
    pub code: OrderRefusalCode,
    pub reason: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    NotFound,
    OrderClosed,
    Busy,
}

pub async fn get_bank_order(
    cx: &Cx,
    id: &str,
    seller_id: &str,
    now: DbTime,
) -> Result<Option<BankOrderView>, DbError> {
    todo!()
}

pub async fn shop_bank_orders(
    cx: &Cx,
    seller_id: &str,
    now: DbTime,
) -> Result<Vec<ShopOrder>, DbError> {
    todo!()
}

pub async fn ad_eligible_listings(
    cx: &Cx,
    seller_id: &str,
) -> Result<Vec<EligibleListing>, AdError> {
    todo!()
}

pub async fn create_bank_order(
    cx: &Cx,
    o: NewOrder<'_>,
) -> Result<Result<BankOrderView, OrderRefusal>, AdError> {
    todo!()
}

pub async fn cancel_bank_order(
    cx: &Cx,
    id: &str,
    seller_id: &str,
    now: DbTime,
) -> Result<Result<BankOrderView, Closed>, DbError> {
    todo!()
}

pub async fn mark_payer_paid(
    cx: &Cx,
    id: &str,
    seller_id: &str,
    now: DbTime,
) -> Result<Result<(BankOrderView, bool), Closed>, DbError> {
    todo!()
}

pub async fn admin_bank_orders(cx: &Cx, now: DbTime) -> Result<Vec<AdminBankOrder>, DbError> {
    todo!()
}

pub async fn mark_bank_order_paid(
    cx: &Cx,
    id: &str,
    admin: &str,
    now: DbTime,
) -> Result<Result<Paid, Closed>, AdError> {
    todo!()
}

pub async fn admin_cancel_bank_order(
    cx: &Cx,
    id: &str,
    admin: &str,
) -> Result<Result<bool, Closed>, DbError> {
    todo!()
}

pub const BANK_VIA: &str = "bank";
