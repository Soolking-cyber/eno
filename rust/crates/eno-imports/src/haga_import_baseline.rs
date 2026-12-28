//! `src/lib/haga-import-baseline.ts`; unit `area:cron-haga-sync#1`, note `area-cron-haga-sync-1.md`.
//!
//! What the 2026-11-25 import wrote as HAGA's dated price lines in each repair listing: a frozen record, never recomputed.
//! The table is exported from the TypeScript into `rust/contract/haga-partner.json`.
//!
//! Others also import `HAGA_IMPORT_TABLES`.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Contract {
    import_tables: HashMap<String, String>,
}

/// Empty only if the file is broken, which the tests rule out.
static TABLES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str::<Contract>(include_str!("../../../contract/haga-partner.json"))
        .map(|c| c.import_tables)
        .unwrap_or_default()
});

/// `HAGA_IMPORT_TABLES[key]`
#[must_use]
pub fn haga_import_table(key: &str) -> Option<&'static str> {
    TABLES.get(key).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_twelve_repair_listings() {
        assert_eq!(TABLES.len(), 12);
        assert_eq!(
            haga_import_table("service-iphone-screen"),
            Some("524d934dc6e55d0dd0c8fd22")
        );
        assert_eq!(haga_import_table("service-watch"), None);
        assert!(TABLES.values().all(|v| v.len() == 24));
    }
}
