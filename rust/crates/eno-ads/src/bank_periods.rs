//! `src/lib/ads/bank-periods.ts`; unit `shared:lib/ads#1`, note `shared-lib_ads-1.md`.
//!
//! The three periods sold by bank transfer. The form in the browser prints these prices from the TypeScript file, which stays.
#![warn(unused, clippy::all, clippy::todo)]

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BankPeriod {
    Week,
    Month,
    Quarter,
}

impl BankPeriod {
    /// `BANK_PERIODS`
    pub const ALL: [Self; 3] = [Self::Week, Self::Month, Self::Quarter];

    /// Exactly one of the three words.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|period| period.as_str() == s)
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Week => "week",
            Self::Month => "month",
            Self::Quarter => "quarter",
        }
    }

    #[must_use]
    pub const fn days(self) -> i64 {
        match self {
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 90,
        }
    }

    #[must_use]
    pub const fn price_vnd(self) -> i64 {
        match self {
            Self::Week => 99_000,
            Self::Month => 349_000,
            Self::Quarter => 899_000,
        }
    }

    /// `bankPeriodSec`: how long the ad runs once paid.
    #[must_use]
    pub const fn seconds(self) -> i32 {
        self.days() as i32 * 86_400
    }
}

/// An unpaid order lapses this long after it was made. No job sweeps: who reads it sees it.
pub const BANK_ORDER_DAYS: i64 = 7;

/// The two statuses of an order that is no ad. No reader of paid ads names them.
pub const BANK_AWAITING: &str = "awaiting_transfer";
pub const BANK_CANCELLED: &str = "cancelled";
