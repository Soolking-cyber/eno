//! `src/lib/posted-filter.ts`; unit `shared:lib#39`, note `shared-lib-39.md`.
//!
//! "Posted in the last …" on rentals. It looks like any other filter (`attr_posted=7d`), but its answer is the column `postedAt`, never a
//! stored attribute. Take the time once per request, or the list and its counts disagree.

#![warn(unused, clippy::all, clippy::todo)]

use crate::taxonomy::facets_for;

pub const POSTED_FACET_KEY: &str = "posted";

/// The values of the address and their hours, in the order of the taxonomy.
pub const POSTED_WINDOWS: [(&str, i64); 3] = [("1d", 24), ("3d", 72), ("7d", 168)];

const HOUR_MS: i64 = 3_600_000;
const STEP_MS: i64 = 5 * 60_000;

/// Whether a view has this filter; the taxonomy decides. Elsewhere it is ignored: nobody could take it off again.
#[must_use]
pub fn posted_offered(category: Option<&str>, subcategory: Option<&str>) -> bool {
    let chosen = |slug: &&str| !slug.is_empty() && *slug != "all";
    category.filter(chosen).is_some_and(|category| {
        facets_for(category, subcategory.filter(chosen))
            .iter()
            .any(|facet| facet.key == POSTED_FACET_KEY)
    })
}

/// The time rounded up to five minutes: the counts are remembered by their question, and one that changes each millisecond is never asked
/// twice. Up, so that nothing older than the label says gets in.
#[must_use]
pub fn posted_now(now_ms: i64) -> i64 {
    match now_ms.rem_euclid(STEP_MS) {
        0 => now_ms,
        over => now_ms.saturating_add(STEP_MS - over),
    }
}

/// The earliest `postedAt` that passes. `None` for a value that is not in [`POSTED_WINDOWS`].
#[must_use]
pub fn posted_cutoff(value: &str, now_ms: i64) -> Option<i64> {
    let (_, hours) = POSTED_WINDOWS.iter().find(|(known, _)| *known == value)?;
    Some(posted_now(now_ms).saturating_sub(hours * HOUR_MS))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn answers_as_typescript() {
        let mut count = 0;
        for line in include_str!("../tests/fixtures/shared-lib-39-posted.jsonl").lines() {
            let (op, a, b, want): (String, Value, Value, Value) =
                serde_json::from_str(line).unwrap();
            let got = match op.as_str() {
                "offered" => json!(posted_offered(a.as_str(), b.as_str())),
                "now" => json!(posted_now(a.as_i64().unwrap())),
                "cutoff" => json!(posted_cutoff(a.as_str().unwrap(), b.as_i64().unwrap())),
                _ => unreachable!(),
            };
            assert_eq!(got, want, "{line}");
            count += 1;
        }
        assert!(count > 300, "{count}");
    }
}
