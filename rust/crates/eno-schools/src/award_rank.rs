//! `src/lib/schools/award-rank.ts`; unit `shared:lib/schools#1`, note `shared-lib_schools-1.md`.
//!
//! The pure half of the Teachers' Choice awards: the window, and how a category is ranked.

// Done: the skeleton's exceptions end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::schools_constants::{AWARD_MIN_REVIEWS, AWARD_MIN_VOTERS, AWARD_PLACES};
use eno_db::DbTime;

use crate::logic::{name_order, wilson_lower};

const ICT_OFFSET_MS: i64 = 7 * 3_600_000;
const DAY_MS: i64 = 86_400_000;
/// The last instant a JavaScript `Date` can hold.
const MAX_DATE_MS: i64 = 8_640_000_000_000_000;

/// Days from 1970-01-01 to 1 January of `year`, in the calendar JavaScript uses (proleptic Gregorian).
const fn new_year_day(year: i64) -> i64 {
    let before = year - 1;
    let leaps = before.div_euclid(4) - before.div_euclid(100) + before.div_euclid(400);
    // 477 leap years lie before 1970.
    (year - 1970) * 365 + leaps - 477
}

/// An award year is Saigon's calendar year: the instants `[start, end)` in milliseconds. `None` where TypeScript's
/// `Date` is invalid. For the years TypeScript accepts (2026 and later).
#[must_use]
pub fn award_window_millis(year: i32) -> Option<(i64, i64)> {
    let at = |year: i64| {
        let utc = new_year_day(year).checked_mul(DAY_MS)?;
        (utc.abs() <= MAX_DATE_MS).then_some(utc - ICT_OFFSET_MS)
    };
    Some((at(i64::from(year))?, at(i64::from(year) + 1)?))
}

/// [`award_window_millis`] as times; `None` also for a year no time of ours can hold.
#[must_use]
pub fn award_window(year: i32) -> Option<(DbTime, DbTime)> {
    let (start, end) = award_window_millis(year)?;
    Some((DbTime::from_millis(start)?, DbTime::from_millis(end)?))
}

/// The award year open at `now` (Vietnam keeps no daylight saving).
#[must_use]
pub fn current_award_year(now: DbTime) -> i32 {
    DbTime::from_millis(now.millis() + ICT_OFFSET_MS)
        .unwrap_or(now)
        .as_utc()
        .year()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tally {
    pub school_id: String,
    pub name: String,
    pub up: i64,
    pub down: i64,
    pub reviews: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub tally: Tally,
    pub voters: i64,
    pub score: f64,
}

/// A majority, not just volume: enough voters and reviews, and more of the voters for it than against.
#[must_use]
pub fn qualifies(t: &Tally) -> bool {
    t.up + t.down >= AWARD_MIN_VOTERS && t.reviews >= AWARD_MIN_REVIEWS && t.up > t.down
}

/// A category's qualified schools, best first: the Wilson bound, then more voters, then the name.
#[must_use]
pub fn rank_category(tallies: Vec<Tally>) -> Vec<Standing> {
    let mut out: Vec<Standing> = tallies
        .into_iter()
        .filter(qualifies)
        // Clamped: the floating point can land a hair outside [0, 1], and the table's CHECK refuses that.
        .map(|tally| Standing {
            voters: tally.up + tally.down,
            score: wilson_lower(tally.up, tally.down).clamp(0.0, 1.0),
            tally,
        })
        .collect();
    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.voters.cmp(&a.voters))
            .then_with(|| name_order(&a.tally.name, &b.tally.name))
    });
    out
}

/// The places awarded: the first [`AWARD_PLACES`], ranked from 1.
#[must_use]
pub fn places_of(ranked: &[Standing]) -> Vec<(i32, &Standing)> {
    (1..).zip(ranked.iter().take(AWARD_PLACES)).collect()
}

#[cfg(test)]
#[path = "award_rank_tests.rs"]
mod tests;
