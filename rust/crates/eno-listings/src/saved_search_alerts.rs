//! `src/lib/saved-search-alerts.ts`; unit `shared:lib#48`, note `shared-lib-48.md`.
//!
//! Only `isQuietHour` has a caller (the price-drop mail). The planners, the budget and the notified memory have none outside
//! their test and are not ported (decision 2).

#![warn(unused, clippy::all, clippy::todo)]

/// `ALERTS.TZ_OFFSET_MINUTES`, `QUIET_START_HOUR` and `QUIET_END_HOUR`: Vietnam time, 22:00 up to 07:00.
const TZ_OFFSET_MS: i64 = 420 * 60_000;
const QUIET_START_HOUR: i64 = 22;
const QUIET_END_HOUR: i64 = 7;

#[must_use]
pub fn is_quiet_hour(now_ms: i64) -> bool {
    let hour = now_ms.saturating_add(TZ_OFFSET_MS).rem_euclid(86_400_000) / 3_600_000;
    !(QUIET_END_HOUR..QUIET_START_HOUR).contains(&hour)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // a test that cannot read its recording fails
mod tests {
    use super::*;

    #[test]
    fn as_typescript() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-48-quiet.jsonl").lines() {
            let (at, quiet): (i64, bool) = serde_json::from_str(line).unwrap();
            assert_eq!(is_quiet_hour(at), quiet, "{at}");
            n += 1;
        }
        assert!(n > 200, "{n}");
    }
}
