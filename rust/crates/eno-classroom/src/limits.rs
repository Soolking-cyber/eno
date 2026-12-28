//! `src/lib/classroom/limits.ts`; unit `area:classroom#3`, note `area-classroom-3.md`.

use eno_db::DbTime;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Kind {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgeBand {
    ChildYoung,
    Child,
    Teen,
    Adult,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartRefusal {
    WeekLimit,
    DayLimit,
}

pub const STREAK_WEEKS: usize = 26;

pub fn ict_day_start(now: DbTime) -> DbTime {
    todo!()
}

pub fn ict_week_start(now: DbTime) -> DbTime {
    todo!()
}

pub fn streak_window_start(now: DbTime) -> DbTime {
    todo!()
}

pub fn age_range(birth_year: i32, now: DbTime) -> (i32, i32) {
    todo!()
}

pub fn age_band(kind: Kind, birth_year: Option<i32>, now: DbTime) -> AgeBand {
    todo!()
}

pub fn child_birth_year_ok(birth_year: f64, now: DbTime) -> bool {
    todo!()
}

pub fn needs_assent(kind: Kind, y: Option<i32>, now: DbTime) -> bool {
    todo!()
}

pub fn under13(kind: Kind, y: Option<i32>, now: DbTime) -> bool {
    todo!()
}

pub fn effective_minutes(seat_minutes: i32, kind: Kind, y: Option<i32>, now: DbTime) -> i32 {
    todo!()
}

pub fn frequency_refusal(
    week: i64,
    today: i64,
    per_week: i32,
    starts_today: i64,
) -> Option<StartRefusal> {
    todo!()
}

pub fn next_practice_at(r: StartRefusal, now: DbTime) -> DbTime {
    todo!()
}

pub fn weeks_in_a_row(spoken_at: &[DbTime], now: DbTime) -> u32 {
    todo!()
}
