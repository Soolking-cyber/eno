//! `src/lib/ads/bank-periods.ts`; unit `shared:lib/ads#1`, note `shared-lib_ads-1.md`.
//!
//! Others also import `BANK_PERIODS`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankPeriod {
    Week,
    Month,
    Quarter,
}

impl BankPeriod {
    pub fn parse(s: &str) -> Option<Self> {
        todo!()
    }
    pub const fn days(self) -> i64 {
        todo!()
    }
    pub const fn price_vnd(self) -> i64 {
        todo!()
    }
    pub const fn seconds(self) -> i32 {
        todo!()
    }
}

pub const BANK_ORDER_DAYS: i64 = 7;

pub const BANK_AWAITING: &str = "awaiting_transfer";

pub const BANK_CANCELLED: &str = "cancelled";
