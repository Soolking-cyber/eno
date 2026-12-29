//! `src/lib/delete-hold-copy.ts`; unit `area:listings#2`, note `area-listings-2.md`.
//!
//! Why a seller's delete became a hide, in the seller's words. Others also import `DELETE_HOLD_COPY`.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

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

/// `{ en, vi }`, sent as `message`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sentences {
    pub en: String,
    pub vi: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct DeleteHoldCopy {
    account_suspended: Sentences,
    account_held: Sentences,
    open_report: Sentences,
}

impl DeleteHoldCopy {
    /// `DELETE_HOLD_COPY[reason]`
    #[must_use]
    pub fn get(&self, reason: DeleteHoldReason) -> &Sentences {
        match reason {
            DeleteHoldReason::AccountSuspended => &self.account_suspended,
            DeleteHoldReason::AccountHeld => &self.account_held,
            DeleteHoldReason::OpenReport => &self.open_report,
        }
    }
}

/// `rust/contract/delete-hold-copy.json`, written by `scripts/contract/export.ts`. A test reads it: a file that cannot be read
/// gives empty sentences, never a panic.
pub static DELETE_HOLD_COPY: LazyLock<DeleteHoldCopy> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/delete-hold-copy.json"))
        .unwrap_or_default()
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_has_its_sentences() {
        use DeleteHoldReason::{AccountHeld, AccountSuspended, OpenReport};
        let held = DELETE_HOLD_COPY.get(AccountHeld);
        assert_eq!(held, DELETE_HOLD_COPY.get(AccountSuspended));
        assert_ne!(held, DELETE_HOLD_COPY.get(OpenReport));
        assert_eq!(
            held.en,
            "Hidden, not deleted: your account is under review. You can delete it once the review is finished."
        );
        for reason in [AccountHeld, OpenReport] {
            let copy = DELETE_HOLD_COPY.get(reason);
            assert!(copy.en.starts_with("Hidden, not deleted") && copy.vi.starts_with("Đã ẩn"));
        }
    }
}
