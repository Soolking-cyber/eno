//! `src/lib/index-floor.ts`; unit `shared:lib#22`, note `shared-lib-22.md`.

pub const MIN_INDEXABLE_LISTINGS: i64 = 10;

pub const MIN_CATEGORY_LISTINGS: i64 = 1;

pub const STALE_NOINDEX_DAYS: i64 = 14;

pub const STALE_NOINDEX_MS: i64 = STALE_NOINDEX_DAYS * 24 * 60 * 60 * 1000;

/// True when `n` listings are enough for a district page to be indexed, linked and submitted.
pub fn is_indexable_count(n: i64) -> bool {
    n >= MIN_INDEXABLE_LISTINGS
}

/// `staleWindowStart`, in Unix milliseconds.
pub fn stale_window_start_ms(now_ms: i64) -> i64 {
    now_ms.saturating_sub(STALE_NOINDEX_MS)
}

/// True when a page has been under its floor for the whole window.
pub fn below_floor_through_window(live: i64, left_in_window: i64, floor: i64) -> bool {
    live.saturating_add(left_in_window) < floor
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded by `w/shared-lib-22/oracle/pure.ts`.
    #[test]
    fn answers_as_the_type_script() {
        type Rec = (
            [i64; 4],
            Vec<(i64, bool)>,
            Vec<(i64, i64)>,
            Vec<(i64, i64, i64, bool)>,
        );
        let text = include_str!("../tests/fixtures/index-floor.json");
        let Ok((constants, counts, starts, below)) = serde_json::from_str::<Rec>(text) else {
            unreachable!("bad fixture")
        };
        assert_eq!(
            constants,
            [
                MIN_INDEXABLE_LISTINGS,
                MIN_CATEGORY_LISTINGS,
                STALE_NOINDEX_DAYS,
                STALE_NOINDEX_MS
            ]
        );
        for (n, want) in counts {
            assert_eq!(is_indexable_count(n), want, "{n}");
        }
        for (now, want) in starts {
            assert_eq!(stale_window_start_ms(now), want, "{now}");
        }
        for (live, left, floor, want) in below {
            assert_eq!(
                below_floor_through_window(live, left, floor),
                want,
                "{live} {left} {floor}"
            );
        }
    }
}
