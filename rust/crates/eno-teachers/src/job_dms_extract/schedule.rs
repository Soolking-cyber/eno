//! When a cover request is for. Relative words are read against the post's time in Vietnam.

use js_compat::date::{Fields, utc, utc_fields};
use js_compat::number::from_text;
use js_compat::text::trim;

use super::pattern::{Pattern, Units, after, before, cut, group, units};
use super::{Part, Schedule, patterns as p};

const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
const DAY_LABELS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTH_LABELS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const DAY_MS: f64 = 86_400_000.0;

static DAY_WORDS: [&Pattern; 7] = [
    &p::DAY_SUN,
    &p::DAY_MON,
    &p::DAY_TUE,
    &p::DAY_WED,
    &p::DAY_THU,
    &p::DAY_FRI,
    &p::DAY_SAT,
];

/// The day of the post in Vietnam, and the six weeks after it in which a cover can be.
struct Window {
    day: f64,
    base: Fields,
}

impl Window {
    #[expect(clippy::cast_precision_loss, reason = "a time in ms is far below 2^53")]
    fn new(posted_at_ms: i64) -> Option<Self> {
        let day = ((posted_at_ms as f64 + 7.0 * 3_600_000.0) / DAY_MS).floor() * DAY_MS;
        let base = utc_fields(day)?;
        Some(Self { day, base })
    }

    fn plus(&self, days: u8) -> Option<Fields> {
        utc_fields(self.day + f64::from(days) * DAY_MS)
    }

    /// The date when it is one and lies in the window; without a year, the year that puts it there.
    #[expect(clippy::cast_precision_loss, reason = "a year")]
    fn dated(&self, year: Option<f64>, month: f64, day: f64) -> Option<Fields> {
        let base = self.base.year as f64;
        let years = year.map_or(vec![base, base + 1.0, base - 1.0], |year| vec![year]);
        years.into_iter().find_map(|year| {
            let ms = utc(year, month - 1.0, day, 0.0, 0.0, 0.0, 0.0);
            let date = utc_fields(ms)?;
            (f64::from(date.month) == month - 1.0
                && ms >= self.day
                && ms <= self.day + 42.0 * DAY_MS)
                .then_some(date)
        })
    }
}

/// "25/10", "25/10/2026", "25.10.2026": the first that can be the lesson. Never a grade, a fraction or the date of the post.
fn numeric_date(t: &Units, window: &Window) -> Option<Fields> {
    p::NUMERIC_DATE.all(t).find_map(|m| {
        if p::ALWAYS_OPEN.test(cut(t, m.start(), m.end()))
            || p::NOT_THE_DATE_BEFORE.test(before(t, m.start(), 16))
        {
            return None;
        }
        let either = |a, b| group(t, &m, a).or_else(|| group(t, &m, b));
        let (day, month) = (from_text(&either(1, 4)?), from_text(&either(2, 5)?));
        if !(1.0..=31.0).contains(&day) || !(1.0..=12.0).contains(&month) {
            return None;
        }
        let year = either(3, 6).map(|y| match y.len() {
            2 => from_text(&format!("20{y}")),
            _ => from_text(&y),
        });
        window.dated(year, month, day)
    })
}

/// "Oct 25", "25th October". Only the first in the text is looked at.
fn named_date(t: &Units, window: &Window) -> Option<Fields> {
    let m = p::MONTH_NAME_DATE.first(t)?;
    let name = group(t, &m, 1).or_else(|| group(t, &m, 6))?;
    let day = from_text(&group(t, &m, 2).or_else(|| group(t, &m, 4))?);
    let (month, _) = (1_u8..)
        .zip(MONTH_LABELS)
        .find(|(_, label)| name.starts_with(&label.to_ascii_lowercase()))?;
    (day >= 1.0)
        .then(|| window.dated(None, f64::from(month), day))
        .flatten()
}

fn relative_date(t: &Units, window: &Window) -> Option<Fields> {
    if p::TODAY.test(t) {
        return Some(window.base);
    }
    if p::TOMORROW.test(t) {
        return window.plus(1);
    }
    // The weekday named first in the text, not the first of the list.
    let (_, weekday) = (0_u8..)
        .zip(DAY_WORDS)
        .filter_map(|(weekday, pattern)| Some((pattern.first(t)?.start(), weekday)))
        .min_by_key(|(at, _)| *at)?;
    window.plus((weekday + 7 - window.base.weekday) % 7)
}

/// `readSchedule`: `None` when neither a day nor a part of the day is stated.
pub fn read_schedule(t: &Units, posted_at_ms: i64) -> Option<Schedule> {
    let date = Window::new(posted_at_ms).and_then(|window| {
        numeric_date(t, &window)
            .or_else(|| named_date(t, &window))
            .or_else(|| relative_date(t, &window))
    });
    let (part, hour) = read_time(t);
    if date.is_none() && part.is_none() {
        return None;
    }
    let of = |names: &[&'static str], i: u8| names.get(usize::from(i)).copied().unwrap_or("");
    let day_label = date.map(|d| {
        let (weekday, month) = (of(&DAY_LABELS, d.weekday), of(&MONTH_LABELS, d.month));
        format!("{weekday} {} {month}", d.day)
    });
    let part_label = part.map(|part| {
        match part {
            Part::Am => "morning",
            Part::Pm => "afternoon",
            Part::Eve => "evening",
        }
        .to_owned()
    });
    Some(Schedule {
        date: date.map(|d| format!("{}-{:02}-{:02}", d.year, d.month + 1, d.day)),
        day: date.map(|d| of(&DAYS, d.weekday).to_owned()),
        part,
        hour,
        label: [day_label, part_label]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", "),
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Meridiem {
    Am,
    Pm,
}

impl Meridiem {
    /// "am", "p.m.".
    fn parse(s: &str) -> Self {
        if s.starts_with('p') {
            Self::Pm
        } else {
            Self::Am
        }
    }

    /// A word right after a time: "7h toi", "7 in the evening".
    fn after(t: &Units, at: usize) -> Option<Self> {
        let next = after(t, at, 16);
        if p::PM_AFTER.test(next) {
            Some(Self::Pm)
        } else {
            p::AM_AFTER.test(next).then_some(Self::Am)
        }
    }
}

fn part_of(hour: u8) -> Option<Part> {
    match hour {
        6..=11 => Some(Part::Am),
        12..=16 => Some(Part::Pm),
        17..=21 => Some(Part::Eve),
        _ => None,
    }
}

fn hour_of(t: &Units, m: &regress::Match) -> Option<u8> {
    group(t, m, 1)?.parse().ok().filter(|h| *h <= 23)
}

/// The start of the first range. Its "am" or "pm" may stand on either end; without one, 1 to 6 are the afternoon's.
fn range_start(t: &Units) -> Option<(Part, u8)> {
    let m = p::TIME_RANGE.first(t)?;
    if ![2, 3, 4, 6, 7, 8].into_iter().any(|i| m.group(i).is_some()) {
        return None;
    }
    let meridiem = group(t, &m, 4)
        .or_else(|| group(t, &m, 8))
        .map(|s| Meridiem::parse(&s))
        .or_else(|| Meridiem::after(t, m.end()));
    let mut hour = hour_of(t, &m)?;
    if (meridiem == Some(Meridiem::Pm) && hour < 12)
        || (meridiem.is_none() && (1..=6).contains(&hour))
    {
        hour += 12;
    }
    Some((part_of(hour)?, hour))
}

fn clock_time(t: &Units) -> Option<(Part, u8)> {
    p::CLOCK_TIME.all(t).find_map(|m| {
        let (at, end) = (m.start(), m.end());
        let raw = cut(t, at, end);
        // A bare number is a time only in "at 7 in the evening".
        if !p::CLOCK_MARK.test(raw)
            && !(Meridiem::after(t, end).is_some() && p::AT_BEFORE.test(before(t, at, 6)))
        {
            return None;
        }
        // The time of the post, or a length: "2h class".
        if p::POSTED_BEFORE.test(before(t, at, 14))
            || (p::BARE_HOUR.test(&units(trim(&String::from_utf16_lossy(raw))))
                && !p::START_BEFORE.test(before(t, at, 14)))
        {
            return None;
        }
        let hour = hour_of(t, &m)?;
        let meridiem = group(t, &m, 4)
            .map(|s| Meridiem::parse(&s))
            .or_else(|| Meridiem::after(t, end));
        let hour = match meridiem {
            Some(Meridiem::Pm) if hour < 12 => hour + 12,
            Some(Meridiem::Am) if hour == 12 => 0,
            None if (1..=6).contains(&hour) => hour + 12,
            _ => hour,
        };
        Some((part_of(hour)?, hour))
    })
}

/// A Vietnamese word for a part of the day, only in a phrase about time: folded, "tôi" (I) is "toi" too.
fn vi_part(word: &str) -> Pattern {
    Pattern::built(format!(
        r"\b(buoi|ca|lop|vao|day|hoc) {word}\b|\b{word} (thu|t[2-7]|cn|chu nhat|\d)"
    ))
}

static VI_MORNING: std::sync::LazyLock<Pattern> = std::sync::LazyLock::new(|| vi_part("sang"));
static VI_AFTERNOON: std::sync::LazyLock<Pattern> = std::sync::LazyLock::new(|| vi_part("chieu"));
static VI_EVENING: std::sync::LazyLock<Pattern> = std::sync::LazyLock::new(|| vi_part("toi"));

fn read_time(t: &Units) -> (Option<Part>, Option<u8>) {
    if let Some((part, hour)) = range_start(t).or_else(|| clock_time(t)) {
        return (Some(part), Some(hour));
    }
    let words: [(&Pattern, Part); 9] = [
        (&p::THIS_EVENING, Part::Eve),
        (&p::THIS_AFTERNOON, Part::Pm),
        (&p::THIS_MORNING, Part::Am),
        (&p::MORNING, Part::Am),
        (&VI_MORNING, Part::Am),
        (&p::AFTERNOON, Part::Pm),
        (&VI_AFTERNOON, Part::Pm),
        (&p::EVENING, Part::Eve),
        (&VI_EVENING, Part::Eve),
    ];
    let part = words.into_iter().find(|(pattern, _)| pattern.test(t));
    (part.map(|(_, part)| part), None)
}
