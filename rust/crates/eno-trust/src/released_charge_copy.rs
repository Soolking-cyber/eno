//! `src/lib/released-charge-copy.ts`; unit `shared:lib#44`, note `shared-lib-44.md`.
//!
//! The refusal of [`crate::released_charge_gate`] in words, for partners and agents.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::enforcement_machine::scam_released;

pub const RELEASED_CHARGE_CAP_CODE: &str = "released_charge_listing_cap";

pub const RELEASED_CHARGE_MAX_ACTIVE: i64 = scam_released::MAX_ACTIVE_LISTINGS;

/// It names the number of [`RELEASED_CHARGE_MAX_ACTIVE`]; `rust/contract/publish-refusals.json` has the same text, and a test compares.
pub const RELEASED_CHARGE_CAP_MESSAGE: &str = "This shop's scam hold was released, but the confirmed report stays on its record, so it can keep at most 10 active listings while that report stands. Mark one sold or hide one before adding or relisting another.";

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn the_words_are_those_of_the_typescript() {
        let texts: Value =
            serde_json::from_str(include_str!("../../../contract/publish-refusals.json")).unwrap();
        assert_eq!(texts[RELEASED_CHARGE_CAP_CODE], RELEASED_CHARGE_CAP_MESSAGE);
        let number = format!("at most {RELEASED_CHARGE_MAX_ACTIVE} active listings");
        assert!(RELEASED_CHARGE_CAP_MESSAGE.contains(&number));
    }
}
