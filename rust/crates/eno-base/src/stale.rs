//! `src/lib/stale.ts`; unit `shared:lib#55`, note `shared-lib-55.md`.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbTime;

use crate::teachers_constants::TEACHER_LISTING_TYPE;

const DAY_MS: i64 = 86_400_000;

/// Without a confirmation for longer than this, a listing needs one.
pub const STALE_DAYS: i64 = 3;

/// A confirmation moves a listing up in the feed at most once in this time.
pub const BUMP_COOLDOWN_DAYS: i64 = 7;

/// Is the listing in the review "Still available? Tick anything that sold"? Never a teacher's profile: teachers ticked "available" and
/// were marked sold.
#[must_use]
pub fn in_availability_review(listing_type: Option<&str>) -> bool {
    listing_type != Some(TEACHER_LISTING_TYPE)
}

#[must_use]
pub fn can_bump(posted_ms: i64, now_ms: i64) -> bool {
    now_ms.saturating_sub(posted_ms) >= BUMP_COOLDOWN_DAYS * DAY_MS
}

/// Counts from `posted_ms` when the listing was never confirmed.
#[must_use]
pub fn is_stale(confirmed_ms: Option<i64>, posted_ms: i64, now_ms: i64) -> bool {
    now_ms.saturating_sub(confirmed_ms.unwrap_or(posted_ms)) > STALE_DAYS * DAY_MS
}

/// When the listing appeared on eno: "Posted" and `datePosted`. An import's `postedAt` can lie long before its row, so the later of the
/// two counts; for a job the posting date itself.
#[must_use]
pub fn listed_at(posted: DbTime, created: Option<DbTime>, listing_type: Option<&str>) -> DbTime {
    if listing_type == Some("job") {
        return posted;
    }
    created.map_or(posted, |created| created.max(posted))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::storefront_avatar::storefront_avatar_url;

    /// `oracle/pure.ts` of the unit: this file and `storefront-avatar.ts`.
    #[test]
    fn answers_as_the_typescript() {
        let recorded = include_str!("../tests/fixtures/shared-lib-55-small.jsonl");
        let time = |at: &Value| DbTime::from_millis(at.as_i64().unwrap()).unwrap();
        for line in recorded.lines() {
            let (name, a, expected): (String, Vec<Value>, Value) =
                serde_json::from_str(line).unwrap();
            let ms = |at: usize| a[at].as_i64().unwrap();
            let got = match &*name {
                "review" => json!(in_availability_review(a[0].as_str())),
                "bump" => json!(can_bump(ms(0), ms(1))),
                "stale" => json!(is_stale(a[0].as_i64(), ms(1), ms(2))),
                "listed" => {
                    let created = a[1].as_i64().map(|_| time(&a[1]));
                    json!(listed_at(time(&a[0]), created, a[2].as_str()).millis())
                }
                "avatar" => {
                    let owner = a[1].as_array();
                    let owner = owner.map(|owner| (owner[0].as_str(), owner[1].as_str()));
                    json!(storefront_avatar_url(a[0].as_str(), owner))
                }
                _ => unreachable!("{name}"),
            };
            assert_eq!(got, expected, "{line}");
        }
        assert!(recorded.lines().count() > 180);
    }
}
