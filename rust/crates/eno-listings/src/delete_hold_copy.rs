//! `src/lib/delete-hold-copy.ts`; unit `area:listings#2`, note `area-listings-2.md`.
//!
//! Others also import `DELETE_HOLD_COPY`.

use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeleteHoldReason {
    #[serde(rename = "account_suspended")]
    AccountSuspended,
    #[serde(rename = "account_held")]
    AccountHeld,
    #[serde(rename = "open_report")]
    OpenReport,
}
