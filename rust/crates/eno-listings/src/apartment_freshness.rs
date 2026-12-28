//! `src/lib/apartment-freshness.ts`; unit `shared:lib#5`, note `shared-lib-5.md`.
//!
//! How long an imported home counts as offered. The rest of the file plans what the import scripts expire and stays TypeScript with them.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use serde::Deserialize;
use serde::Serialize;

/// Live rows of a source with a wide window that its last date still puts inside it, and those of them a plan would expire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carry {
    pub dated: u64,
    pub missing: u64,
}

/// What an expiry of imported rows would do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpiryPlan {
    pub expire: Vec<String>,
    pub keep: u64,
    /// Never expired, only counted.
    pub no_external_id: u64,
    pub carry: Option<Carry>,
    /// With a reason the plan must not be carried out.
    pub refusal: Option<String>,
}

/// The window in days of every source without one of its own.
pub const FRESH_DAYS: i64 = 7;

/// `WINDOW_DAYS_BY_SELLER`: an agency that touches its listings every few weeks.
const WINDOW_DAYS_BY_SELLER: [(&str, i64); 1] = [("honeycomb-import-seller-0001", 30)];

#[must_use]
pub fn window_days_for(seller: &str) -> i64 {
    WINDOW_DAYS_BY_SELLER
        .iter()
        .find(|(id, _)| *id == seller)
        .map_or(FRESH_DAYS, |(_, days)| *days)
}

#[must_use]
pub fn window_days_by_seller() -> &'static [(&'static str, i64)] {
    &WINDOW_DAYS_BY_SELLER
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Recorded by `w/shared-lib-5/oracle/pure.ts`; the plans are what `planExpiry` wrote.
    #[test]
    fn windows_and_plans_are_the_typescript_s() {
        #[derive(Deserialize)]
        struct Recorded {
            days: i64,
            table: BTreeMap<String, i64>,
            windows: Vec<(String, i64)>,
            plans: Vec<String>,
        }
        let recorded: Recorded = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib-5-freshness.json"
        ))
        .unwrap();
        assert_eq!(FRESH_DAYS, recorded.days);
        let table: BTreeMap<String, i64> = window_days_by_seller()
            .iter()
            .map(|(id, days)| ((*id).to_owned(), *days))
            .collect();
        assert_eq!(table, recorded.table);
        assert!(recorded.windows.len() > 8);
        for (seller, days) in recorded.windows {
            assert_eq!(window_days_for(&seller), days, "{seller:?}");
        }
        assert!(recorded.plans.len() > 3);
        for plan in recorded.plans {
            let ours: ExpiryPlan = serde_json::from_str(&plan).unwrap();
            assert_eq!(js_compat::json::stringify(&ours).unwrap(), plan);
        }
    }
}
