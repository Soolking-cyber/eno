//! `src/lib/visa/eta.ts`: when a visa should be ready, and whether an hour tier can be applied for right now. Both count working days in
//! Ho Chi Minh City. The TypeScript also reads a date written as text; only the browser does that, so here a start is always an instant.

use js_compat::date;

pub use crate::visa_speed::VisaWindow;
use crate::visa_speed::{
    VISA_BUSINESS_HOURS, always_open_visa_window, closed_visa_window, hcm_utc_ms_for_wall_clock,
    hcm_wall_clock_at, parse_visa_speed_code, spec, submission_window, tier_gates_submission,
};

/// The official non-working days, by the calendar of Ho Chi Minh City. An estimate where the state has not announced a year yet, on the
/// safe side: a day too many promises a day late, a missing one promises a visa nobody is at a desk to issue. ⚠️ Extend it before its last
/// year ends, together with `src/lib/visa/eta.ts`; outside the covered years there is no answer at all.
pub const VIETNAM_PUBLIC_HOLIDAYS: &[&str] = &[
    "2026-01-01",
    "2026-02-14",
    "2026-02-15",
    "2026-02-16",
    "2026-02-17",
    "2026-02-18",
    "2026-02-19",
    "2026-02-20",
    "2026-02-21",
    "2026-02-22",
    "2026-04-25",
    "2026-04-26",
    "2026-04-27",
    "2026-04-30",
    "2026-05-01",
    "2026-05-02",
    "2026-05-03",
    "2026-08-29",
    "2026-08-30",
    "2026-08-31",
    "2026-09-01",
    "2026-09-02",
    "2026-11-24",
    "2027-01-01",
    "2027-02-04",
    "2027-02-05",
    "2027-02-06",
    "2027-02-07",
    "2027-02-08",
    "2027-02-09",
    "2027-02-10",
    "2027-02-11",
    "2027-02-12",
    "2027-02-13",
    "2027-02-14",
    "2027-04-16",
    "2027-04-30",
    "2027-05-01",
    "2027-05-02",
    "2027-05-03",
    "2027-09-01",
    "2027-09-02",
    "2027-09-03",
    "2027-11-24",
    "2028-01-01",
    "2028-01-03",
    "2028-01-22",
    "2028-01-23",
    "2028-01-24",
    "2028-01-25",
    "2028-01-26",
    "2028-01-27",
    "2028-01-28",
    "2028-01-29",
    "2028-01-30",
    "2028-01-31",
    "2028-02-01",
    "2028-04-03",
    "2028-04-04",
    "2028-04-30",
    "2028-05-01",
    "2028-05-02",
    "2028-09-01",
    "2028-09-02",
    "2028-09-03",
    "2028-09-04",
    "2028-11-24",
];

pub const VIETNAM_HOLIDAYS_COVERED_FROM: i64 = 2026;
pub const VIETNAM_HOLIDAYS_COVERED_THROUGH: i64 = 2028;

/// Closures longer than this get no promise.
const MOST_CLOSED_DAYS: u32 = 60;
const MOST_STEPS: u32 = 90;

/// Somebody who brings holidays of their own also answers for the years.
struct Calendar<'a> {
    holidays: &'a [&'a str],
    any_year: bool,
}

impl<'a> Calendar<'a> {
    fn new(own: Option<&'a [&'a str]>) -> Self {
        Self {
            holidays: own.unwrap_or(VIETNAM_PUBLIC_HOLIDAYS),
            any_year: own.is_some(),
        }
    }

    fn covers(&self, year: i64) -> bool {
        self.any_year
            || (VIETNAM_HOLIDAYS_COVERED_FROM..=VIETNAM_HOLIDAYS_COVERED_THROUGH).contains(&year)
    }

    fn is_working(&self, day: Day) -> bool {
        let weekday = date::utc_fields(day.utc(0)).map(|f| f.weekday);
        if matches!(weekday, Some(0 | 6)) {
            return false;
        }
        let key = format!("{}-{:02}-{:02}", day.year, day.month, day.day);
        !self.holidays.contains(&key.as_str())
    }
}

/// A day of the calendar, months from 1.
#[derive(Clone, Copy)]
struct Day {
    year: i64,
    month: u32,
    day: u32,
}

impl Day {
    /// The day in Ho Chi Minh City at an instant.
    fn at(ms: f64) -> Option<Self> {
        let wall = hcm_wall_clock_at(ms)?;
        Some(Self {
            year: wall.year,
            month: wall.month,
            day: wall.day,
        })
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "a year of a JavaScript date has at most six digits"
    )]
    fn utc(self, days_later: u32) -> f64 {
        let (month, day) = (f64::from(self.month) - 1.0, self.day + days_later);
        date::utc(self.year as f64, month, f64::from(day), 0.0, 0.0, 0.0, 0.0)
    }

    /// `None` at the end of JavaScript's calendar.
    fn next(self) -> Option<Self> {
        let next = date::utc_fields(self.utc(1))?;
        Some(Self {
            year: next.year,
            month: u32::from(next.month) + 1,
            day: u32::from(next.day),
        })
    }

    /// The instant of `HH:MM` in Ho Chi Minh City on this day.
    fn clock(self, time: &str) -> f64 {
        let (hour, minute) = time.split_once(':').unwrap_or((time, ""));
        let number = |s: &str| s.parse().unwrap_or(0);
        hcm_utc_ms_for_wall_clock(
            self.year,
            self.month,
            i64::from(self.day),
            number(hour),
            number(minute),
        )
    }
}

/// Goes from working day to working day. One count of steps for the whole walk.
struct Walk<'a> {
    calendar: Calendar<'a>,
    day: Day,
    steps: u32,
}

impl Walk<'_> {
    /// Moves on to a working day, or stays on one. `None`: closed for too long, or in a year the table does not cover.
    fn settle(&mut self) -> Option<()> {
        while !self.calendar.is_working(self.day) {
            self.day = self.day.next()?;
            self.steps += 1;
            if self.steps > MOST_CLOSED_DAYS {
                return None;
            }
        }
        self.calendar.covers(self.day.year).then_some(())
    }

    fn next(&mut self) -> Option<()> {
        self.day = self.day.next()?;
        self.settle()
    }
}

/// When a visa whose desk clock starts at `started_ms` (the payment) should be ready. `None` for an unknown speed, an invalid instant, and
/// where no honest promise exists. `holidays` replaces the table: for tests.
pub fn expected_visa_ready_at(
    started_ms: f64,
    speed: &str,
    holidays: Option<&[&str]>,
) -> Option<f64> {
    let spec = spec(parse_visa_speed_code(speed)?);
    let start = date::time_clip(started_ms);
    if !start.is_finite() {
        return None;
    }
    let (open, close) = VISA_BUSINESS_HOURS;
    // A tier without cutoffs counts everything paid before the desk closes.
    let at_close = [close];
    let cutoffs = if spec.cutoffs.is_empty() {
        &at_close
    } else {
        spec.cutoffs
    };
    let last = cutoffs.last()?;
    let mut walk = Walk {
        calendar: Calendar::new(holidays),
        day: Day::at(start)?,
        steps: 0,
    };

    // The batch: the first cutoff strictly after the payment, on the first working day that still has one.
    walk.settle()?;
    if start >= walk.day.clock(last) {
        walk.next()?;
    }
    let after = |c: &&&str| walk.day.clock(c) > start;
    let batch = walk.day.clock(cutoffs.iter().find(after).unwrap_or(last));

    // The day of the batch is day 1.
    if let Some(days) = spec.turnaround_business_days.filter(|d| *d > 0) {
        for _ in 1..days {
            walk.next()?;
        }
        return Some(walk.day.clock(close));
    }

    let hours = spec.turnaround_business_hours.filter(|h| *h > 0)?;
    let (mut now, mut left) = (start.max(batch), f64::from(hours) * 3_600_000.0);
    while left > 0.0 {
        let available = walk.day.clock(close) - now;
        if available >= left {
            now += left;
            left = 0.0;
        } else {
            left -= available.max(0.0);
            walk.next()?;
            now = walk.day.clock(open);
        }
        walk.steps += 1;
        if walk.steps > MOST_STEPS {
            return None;
        }
    }
    Some(now)
}

/// Can this speed be applied for at `now_ms`? Only the hour tiers ever close: outside working days, after their last cutoff, and in years
/// the table does not cover. An unknown code or an invalid instant is closed too.
pub fn submission_gate(code: &str, now_ms: f64, holidays: Option<&[&str]>) -> VisaWindow {
    let now = date::time_clip(now_ms);
    let Some(speed) = parse_visa_speed_code(code).filter(|_| now.is_finite()) else {
        return closed_visa_window();
    };
    if !tier_gates_submission(speed) {
        return always_open_visa_window();
    }
    let calendar = Calendar::new(holidays);
    let Some(today) = Day::at(now).filter(|d| calendar.covers(d.year)) else {
        return closed_visa_window();
    };
    if calendar.is_working(today) {
        let open = submission_window(speed, now);
        if open.accepting_now {
            return open;
        }
    }
    reopening(today, calendar, spec(speed).cutoffs).unwrap_or_else(closed_visa_window)
}

/// Closed today: the first cutoff of the next working day, and the midnight before it.
fn reopening(today: Day, calendar: Calendar<'_>, cutoffs: &[&str]) -> Option<VisaWindow> {
    let mut walk = Walk {
        calendar,
        day: today,
        steps: 0,
    };
    walk.next()?;
    Some(VisaWindow {
        accepting_now: false,
        next_cutoff_iso: Some(date::to_iso_string(walk.day.clock(cutoffs.iter().min()?))?),
        next_opens_iso: Some(date::to_iso_string(walk.day.clock("00:00"))?),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Written by `eta.ts` itself: every speed around every cutoff, holiday, weekend and end of the covered years, and with calendars that
    /// are closed for 40 to 200 days.
    fn recorded() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib_visa-4-eta.json")).unwrap()
    }

    fn each(recorded: &Value, which: &str, check: impl Fn(&[Value], Option<&[&str]>)) -> usize {
        let lists: Vec<Vec<&str>> = recorded["lists"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                let days = l.as_array().unwrap().iter();
                days.map(|d| d.as_str().unwrap()).collect()
            })
            .collect();
        let cases = recorded[which].as_array().unwrap();
        for case in cases {
            let case = case.as_array().unwrap();
            let list = usize::try_from(case[2].as_i64().unwrap()).ok();
            check(case, list.map(|i| lists[i].as_slice()));
        }
        cases.len()
    }

    #[test]
    fn the_table_is_the_one_of_the_typescript() {
        assert_eq!(
            serde_json::json!(VIETNAM_PUBLIC_HOLIDAYS),
            recorded()["holidays"]
        );
    }

    #[test]
    fn a_visa_is_ready_when_the_typescript_says_so() {
        let n = each(&recorded(), "eta", |case, holidays| {
            let ready = expected_visa_ready_at(
                case[0].as_f64().unwrap(),
                case[1].as_str().unwrap(),
                holidays,
            );
            assert_eq!(ready, case[3].as_f64(), "{case:?}");
        });
        assert!(n > 500);
    }

    #[test]
    fn the_gate_opens_and_closes_as_in_the_typescript() {
        let n = each(&recorded(), "gate", |case, holidays| {
            let window = submission_gate(
                case[1].as_str().unwrap(),
                case[0].as_f64().unwrap(),
                holidays,
            );
            let answer = (
                window.accepting_now,
                window.next_cutoff_iso.as_deref(),
                window.next_opens_iso.as_deref(),
            );
            let expected = (
                case[3].as_bool().unwrap(),
                case[4].as_str(),
                case[5].as_str(),
            );
            assert_eq!(answer, expected, "{case:?}");
        });
        assert!(n > 500);
    }

    #[test]
    fn no_instant_means_no_promise() {
        for ms in [f64::NAN, f64::INFINITY, 9e15] {
            assert_eq!(expected_visa_ready_at(ms, "1D", Some(&[])), None);
            assert!(!submission_gate("normal", ms, None).accepting_now);
        }
    }
}
