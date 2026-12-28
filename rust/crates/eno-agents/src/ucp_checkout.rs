//! `src/lib/ucp/checkout.ts`; unit `shared:lib/ucp#2`, note `shared-lib_ucp-2.md`.

use crate::ucp_ad_item::Lang;
use eno_ads::bank::BankOrderView;
use eno_ads::bank_periods::BankPeriod;
use eno_ads::book::AdError;
use eno_ads::book::AdRow;
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_fetch::Reply;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

/// The note gives no type for `v`.
#[derive(Clone, Debug)]
pub struct Session {
    pub v: BankPeriod,
    pub id: String,
    pub profile: String,
    pub listing_id: String,
    pub period: BankPeriod,
    pub title: Option<String>,
    pub image: Option<String>,
    pub lang: Lang,
    pub created_at: String,
    pub expires_at: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Order {},
    Pending {
        pending: bool,
        seller_id: String,
        at: DbTime,
        token: String,
    },
    Canceled {
        canceled: bool,
        at: DbTime,
    },
}

#[derive(Clone, Debug)]
pub struct Refusal {
    pub code: &'static str,
    pub message: &'static str,
    pub path: &'static str,
}

#[derive(Debug)]
pub enum CheckoutFailure {
    Refused(Refusal),
    Internal(AdError),
}

pub fn continue_url(id: &str) -> String {
    todo!()
}

pub fn checkout_view(
    s: &Session,
    link: Option<&Link>,
    order: Option<&AdRow>,
    now: DbTime,
    cfg_set: bool,
) -> Reply {
    todo!()
}

pub async fn create_checkout(
    cx: &Cx,
    body: &Value,
    profile: &str,
    now: DbTime,
) -> Result<Reply, CheckoutFailure> {
    todo!()
}

pub async fn get_checkout(
    cx: &Cx,
    id: &str,
    profile: &str,
    now: DbTime,
) -> Result<Option<Reply>, CheckoutFailure> {
    todo!()
}

pub async fn update_checkout(
    cx: &Cx,
    id: &str,
    body: &Value,
    profile: &str,
    now: DbTime,
) -> Result<Option<Reply>, CheckoutFailure> {
    todo!()
}

pub async fn complete_checkout(
    cx: &Cx,
    id: &str,
    body: Option<&Value>,
    profile: &str,
    now: DbTime,
) -> Result<Option<Reply>, CheckoutFailure> {
    todo!()
}

pub async fn cancel_checkout(
    cx: &Cx,
    id: &str,
    profile: &str,
    now: DbTime,
) -> Result<Option<Reply>, CheckoutFailure> {
    todo!()
}

#[derive(Clone, Debug, Serialize)]
pub struct PaySummary {}

pub async fn pay_summary(
    cx: &Cx,
    id: &str,
    seller_id: Option<&str>,
    now: DbTime,
) -> Result<Option<PaySummary>, AdError> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct PayRefusal {
    pub status: u16,
    pub code: &'static str,
    pub reason: Option<&'static str>,
}

pub async fn pay_checkout(
    cx: &Cx,
    id: &str,
    seller_id: Option<&str>,
    profile_id: Uuid,
    shown_listing: &str,
    shown_period: BankPeriod,
    now: DbTime,
) -> Result<Result<BankOrderView, PayRefusal>, AdError> {
    todo!()
}
