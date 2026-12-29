//! `src/lib/classroom/limits.ts`; unit `area:classroom#3`, note `area-classroom-3.md`.
//!
//! The rules about time and age. Days and weeks are those of Vietnam, which has no summer time.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbTime;

use crate::constants::{ADULT_AGE, CHILD_ASSENT_AGE, LIMITS, SPATIUS_CHILD_AGE, words};

const ICT_MS: i64 = 7 * 3_600_000;
const DAY_MS: i64 = 86_400_000;
const WEEK_MS: i64 = 7 * DAY_MS;

words! {
    /// `ClassroomLearner.kind`: the account holder, or a child of theirs.
    Kind { SelfLearner = "self", Child = "child" }
}

impl Kind {
    /// Whatever is not a child is the account holder.
    #[must_use]
    pub fn from_db(word: &str) -> Self {
        Self::of(word).unwrap_or(Self::SelfLearner)
    }
}

words! {
    /// How the tutor talks to a learner: under 10, 10 to 12, 13 to 17, grown up.
    AgeBand { ChildYoung = "child-young", Child = "child", Teen = "teen", Adult = "adult" }
}

words! {
    StartRefusal { WeekLimit = "week_limit", DayLimit = "day_limit" }
}

/// This week and the 25 before it.
pub const STREAK_WEEKS: usize = 26;
const STREAK_BACK_MS: i64 = 25 * WEEK_MS;

/// `now` moved. Every time of a request is far inside the range of dates.
fn moved(now: DbTime, millis: i64) -> DbTime {
    DbTime::from_millis(now.millis() + millis).unwrap_or(now)
}

/// 00:00 in Vietnam of the day `now` falls on.
#[must_use]
pub fn ict_day_start(now: DbTime) -> DbTime {
    moved(now, -(now.millis() + ICT_MS).rem_euclid(DAY_MS))
}

/// Monday 00:00 in Vietnam of the week `now` falls in: the practice week.
#[must_use]
pub fn ict_week_start(now: DbTime) -> DbTime {
    let day = ict_day_start(now);
    // 1 January 1970 was a Thursday.
    let since_monday = ((day.millis() + ICT_MS).div_euclid(DAY_MS) + 3).rem_euclid(7);
    moved(day, -since_monday * DAY_MS)
}

/// The youngest and the oldest a person born in this year can be. Every rule picks the end that protects the child.
#[must_use]
pub fn age_range(birth_year: i32, now: DbTime) -> (i32, i32) {
    let year = moved(now, ICT_MS).as_utc().year();
    let oldest = year.saturating_sub(birth_year);
    (oldest.saturating_sub(1).max(0), oldest)
}

/// The younger one when unsure: simpler words are never unsafe.
#[must_use]
pub fn age_band(kind: Kind, birth_year: Option<i32>, now: DbTime) -> AgeBand {
    let (Kind::Child, Some(born)) = (kind, birth_year) else {
        return AgeBand::Adult;
    };
    match i64::from(age_range(born, now).0) {
        ..10 => AgeBand::ChildYoung,
        10..SPATIUS_CHILD_AGE => AgeBand::Child,
        SPATIUS_CHILD_AGE..ADULT_AGE => AgeBand::Teen,
        _ => AgeBand::Adult,
    }
}

/// The year of a child who is certainly 3 and may still be 17.
#[must_use]
pub fn child_birth_year(birth_year: f64, now: DbTime) -> Option<i32> {
    // Outside of these numbers the cast changes the value, and nobody has that age.
    #[allow(clippy::cast_possible_truncation)]
    let year = birth_year as i32;
    let whole = f64::from(year) == birth_year;
    (whole && (3..ADULT_AGE).contains(&age_range(year, now).0.into())).then_some(year)
}

/// Does this child give their own yes? Asked as soon as they might be old enough.
#[must_use]
pub fn needs_assent(kind: Kind, birth_year: Option<i32>, now: DbTime) -> bool {
    kind == Kind::Child
        && birth_year.is_some_and(|born| i64::from(age_range(born, now).1) >= CHILD_ASSENT_AGE)
}

/// Possibly under 13.
#[must_use]
pub fn under13(kind: Kind, birth_year: Option<i32>, now: DbTime) -> bool {
    kind == Kind::Child
        && birth_year.is_some_and(|born| i64::from(age_range(born, now).0) < SPATIUS_CHILD_AGE)
}

/// The minutes a session gets: what the seat says, less for a child under 13.
#[must_use]
pub fn effective_minutes(
    seat_minutes: i32,
    kind: Kind,
    birth_year: Option<i32>,
    now: DbTime,
) -> i32 {
    if !under13(kind, birth_year, now) {
        return seat_minutes;
    }
    i32::try_from(LIMITS.child_under_13_minutes).map_or(seat_minutes, |most| seat_minutes.min(most))
}

/// May the learner start now? `week` and `today` count the sessions they spoke in, `starts_today` every start: a retry after a refused
/// microphone is allowed, an endless one is not. The week comes first, or "tomorrow" would be a promise the next start breaks.
#[must_use]
pub fn frequency_refusal(
    week: i64,
    today: i64,
    per_week: i32,
    starts_today: i64,
) -> Option<StartRefusal> {
    if week >= i64::from(per_week) {
        return Some(StartRefusal::WeekLimit);
    }
    (today >= LIMITS.sessions_per_day || starts_today >= LIMITS.starts_per_day)
        .then_some(StartRefusal::DayLimit)
}

/// The next midnight, or the next Monday, in Vietnam.
#[must_use]
pub fn next_practice_at(refusal: StartRefusal, now: DbTime) -> DbTime {
    match refusal {
        StartRefusal::DayLimit => moved(ict_day_start(now), DAY_MS),
        StartRefusal::WeekLimit => moved(ict_week_start(now), WEEK_MS),
    }
}

/// The start of the oldest week a streak looks at, for the query that feeds [`weeks_in_a_row`].
#[must_use]
pub fn streak_window_start(now: DbTime) -> DbTime {
    moved(ict_week_start(now), -STREAK_BACK_MS)
}

/// How many weeks in a row the learner practised. `spoken_at`: the starts of the sessions they spoke in. Counted back from last week; this
/// week adds one as soon as it has a session, and does not break the run before.
#[must_use]
pub fn weeks_in_a_row(spoken_at: &[DbTime], now: DbTime) -> u32 {
    let monday = ict_week_start(now).millis();
    let mut practised = [false; STREAK_WEEKS];
    for at in spoken_at.iter().filter(|at| **at <= now) {
        // 0 is this week, 1 the seven days before its Monday.
        let back = (monday - at.millis() + WEEK_MS - 1)
            .div_euclid(WEEK_MS)
            .max(0);
        if let Some(week) = usize::try_from(back)
            .ok()
            .and_then(|back| practised.get_mut(back))
        {
            *week = true;
        }
    }
    let [this_week, before @ ..] = practised;
    let run = before.iter().take_while(|week| **week).count();
    u32::try_from(run).unwrap_or(0) + u32::from(this_week)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// What the oracle recorded, one case a line. `AREA_CLASSROOM_3_FULL`: the folder with all of it, unpacked.
    pub(crate) fn recorded(name: &str, sample: &str) -> Vec<Value> {
        let text = match std::env::var("AREA_CLASSROOM_3_FULL") {
            Ok(all) => std::fs::read_to_string(format!("{all}/{name}.jsonl")).unwrap(),
            Err(_) => sample.to_owned(),
        };
        let lines = text.lines();
        lines.map(|l| js_compat::json::parse(l).unwrap()).collect()
    }

    #[test]
    fn every_rule_as_in_typescript() {
        let mut seen = 0;
        let sample = include_str!("../tests/fixtures/area-classroom-3-limits.jsonl");
        for case in recorded("limits", sample) {
            let time = |v: &Value| DbTime::from_millis(v.as_i64().unwrap()).unwrap();
            let n = |v: &Value| i32::try_from(v.as_i64().unwrap()).unwrap();
            let [name, args, want] = [&case[0], &case[1], &case[2]];
            let ours = match name.as_str().unwrap() {
                "starts" => {
                    let now = time(&args[0]);
                    let next = [StartRefusal::DayLimit, StartRefusal::WeekLimit];
                    let next = next.map(|r| next_practice_at(r, now));
                    json!([
                        ict_day_start(now),
                        ict_week_start(now),
                        next,
                        streak_window_start(now)
                    ])
                }
                "age" => {
                    let (kind, now) = (Kind::from_db(args[0].as_str().unwrap()), time(&args[2]));
                    let born = args[1].as_i64().map(|y| i32::try_from(y).unwrap());
                    let minutes = [5, 10, 20].map(|m| effective_minutes(m, kind, born, now));
                    json!([
                        born.map(|born| age_range(born, now)),
                        age_band(kind, born, now),
                        needs_assent(kind, born, now),
                        under13(kind, born, now),
                        minutes
                    ])
                }
                "year" => {
                    let year = args[0]
                        .as_f64()
                        .unwrap_or_else(|| args[0].as_str().unwrap().parse().unwrap());
                    json!(child_birth_year(year, time(&args[1])).is_some())
                }
                "often" => json!(frequency_refusal(
                    n(&args[0]).into(),
                    n(&args[1]).into(),
                    n(&args[2]),
                    n(&args[3]).into()
                )),
                "streak" => {
                    let spoken: Vec<DbTime> =
                        args[0].as_array().unwrap().iter().map(time).collect();
                    json!(weeks_in_a_row(&spoken, time(&args[1])))
                }
                other => unreachable!("{other}"),
            };
            assert_eq!(&ours, want, "{case}");
            seen += 1;
        }
        assert!(seen > 400, "{seen}");
        assert_eq!(STREAK_WEEKS, 26);
    }
}
