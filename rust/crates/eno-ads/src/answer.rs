//! `src/lib/ads/answer.ts`; unit `shared:lib/ads#1`, note `shared-lib_ads-1.md`.
//!
//! What the HTTP answer and the MCP tool both say about an ad and about a payment.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbTime;
use serde::Serialize;

use crate::{
    book::AdRow,
    reasons::{UNPAID_CANCELLED, UNPAID_EXPIRED},
};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AdView {
    pub id: String,
    pub listing_id: Option<String>,
    pub creative_id: Option<String>,
    pub status: String,
    pub hours: i32,
    pub starts_at: Option<DbTime>,
    pub ends_at: Option<DbTime>,
    pub tx_hash: Option<String>,
    pub network: String,
    pub amount_atomic: String,
}

#[must_use]
pub fn ad_view(ad: &AdRow) -> AdView {
    AdView {
        id: ad.id.clone(),
        listing_id: ad.listing_id.clone(),
        creative_id: ad.creative_id.clone(),
        status: ad.status.clone(),
        hours: whole_hours(ad.duration_sec),
        starts_at: ad.starts_at,
        ends_at: ad.ends_at,
        tx_hash: ad.tx_hash.clone(),
        network: ad.network.clone(),
        amount_atomic: ad.amount.clone(),
    }
}

/// `Math.round`: a half goes up, also below zero.
pub(crate) fn whole_hours(seconds: i32) -> i32 {
    seconds.div_euclid(3600) + i32::from(seconds.rem_euclid(3600) >= 1800)
}

pub const PENDING_MESSAGE: &str = "The payment's outcome is not known yet. First repeat this request with the SAME payment (one payment is never charged twice): if it reached the network, the ad starts as soon as it is found there; if it did not, it expires unused within minutes, and only once that repeat answers that it expired should you sign a new payment.";

/// Why no ad was started, with the reason of [`crate::book::BookResult`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaymentRefusal<'a> {
    Invalid(&'a str),
    Failed(&'a str),
}

/// What the buyer reads. A refused settlement may still land, until its authorization expired unused or was cancelled.
#[must_use]
pub fn book_failure_message(r: PaymentRefusal<'_>) -> String {
    match r {
        PaymentRefusal::Invalid(reason) => format!(
            "The payment was not accepted ({reason}); nothing was charged. Sign a new payment for the offer in accepts[0]."
        ),
        PaymentRefusal::Failed(reason @ (UNPAID_EXPIRED | UNPAID_CANCELLED)) => format!(
            "That payment expired or was cancelled without being charged ({reason}). Sign a new payment for the offer in accepts[0]."
        ),
        PaymentRefusal::Failed(reason) => format!(
            "The payment did not go through ({reason}). If it still reaches the network before it expires, the ad starts then; one payment is never charged twice."
        ),
    }
}
