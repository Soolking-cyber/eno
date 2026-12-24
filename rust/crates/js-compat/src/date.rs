//! `Date` in UTC, where the server runs. An instant is a JavaScript time value: whole milliseconds, NaN for an invalid date.

const DAY_MS: f64 = 86_400_000.0;
const MAX_MS: f64 = 8.64e15;
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// `Date.UTC(year, month, day, hour, minute, second, ms)`: months from 0, any field may run over (`31 February` is 3 March),
/// and years 0 to 99 mean 1900 to 1999.
#[must_use]
pub fn utc(year: f64, month: f64, day: f64, hour: f64, minute: f64, second: f64, ms: f64) -> f64 {
    let year = if (0.0..=99.0).contains(&year.trunc()) {
        1900.0 + year.trunc()
    } else {
        year.trunc()
    };
    let month = month.trunc();
    let days =
        days_from_civil(year + (month / 12.0).floor(), month.rem_euclid(12.0)) + day.trunc() - 1.0;
    time_clip(
        days * DAY_MS
            + hour.trunc() * 3_600_000.0
            + minute.trunc() * 60_000.0
            + second.trunc() * 1000.0
            + ms.trunc(),
    )
}

/// What `new Date(ms)` keeps: whole milliseconds within 8.64e15 of 1970, else NaN.
#[must_use]
pub fn time_clip(ms: f64) -> f64 {
    if ms.abs() <= MAX_MS {
        ms.trunc() + 0.0
    } else {
        f64::NAN
    }
}

/// The calendar in UTC. `month` counts from 0 and `weekday` from Sunday, as `getUTCMonth` and `getUTCDay` do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fields {
    pub year: i64,
    pub month: u8,
    pub day: u8,
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub ms: u16,
}

/// The `getUTC…` fields of `new Date(ms)`, `None` for an invalid date.
#[must_use]
pub fn utc_fields(ms: f64) -> Option<Fields> {
    let ms = time_clip(ms);
    if ms.is_nan() {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "time_clip bounds it to 8.64e15"
    )]
    let ms = ms as i64;
    let (days, rest) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // Howard Hinnant's civil_from_days: years start in March, so the leap day comes last.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_month = (5 * day_of_year + 2) / 153;
    let month = (march_month + 2) % 12;
    let small = |n: i64| u8::try_from(n).unwrap_or(0);
    Some(Fields {
        year: year_of_era + era * 400 + i64::from(month < 2),
        month: small(month),
        day: small(day_of_year - (153 * march_month + 2) / 5 + 1),
        weekday: small((days + 4).rem_euclid(7)),
        hour: small(rest / 3_600_000),
        minute: small(rest / 60_000 % 60),
        second: small(rest / 1000 % 60),
        ms: u16::try_from(rest % 1000).unwrap_or(0),
    })
}

/// `new Date(ms).toISOString()`, `None` where JavaScript throws a `RangeError`.
#[must_use]
pub fn to_iso_string(ms: f64) -> Option<String> {
    let f = utc_fields(ms)?;
    let year = match f.year {
        0..=9999 => format!("{:04}", f.year),
        10_000.. => format!("+{:06}", f.year),
        _ => format!("-{:06}", f.year.abs()),
    };
    Some(format!(
        "{year}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        f.month + 1,
        f.day,
        f.hour,
        f.minute,
        f.second,
        f.ms
    ))
}

/// `Date.parse` was given a form this crate does not read, so JavaScript's answer is not known here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownDateFormat;

impl std::fmt::Display for UnknownDateFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a date format js-compat does not read")
    }
}

impl std::error::Error for UnknownDateFormat {}

/// `Date.parse(s)` for the forms the server reads: ISO 8601, Postgres text (`2026-12-25 03:57:00.123+00`) and an HTTP date.
/// NaN where JavaScript says NaN.
///
/// # Errors
/// For any other text. JavaScript guesses at many of those (`"12"` is December 2001), so the caller must choose.
pub fn parse(s: &str) -> Result<f64, UnknownDateFormat> {
    if !s.bytes().any(|b| b.is_ascii_digit()) {
        return Ok(f64::NAN);
    }
    // Bun overflows on a tenth decimal of a second and answers with a wrong millisecond.
    let decimals = s.split('.').nth(1).unwrap_or("");
    if decimals.bytes().take_while(u8::is_ascii_digit).count() > 9 {
        return Err(UnknownDateFormat);
    }
    // A calendar date followed by T is ISO or nothing: JavaScript guesses at no other text of that shape.
    let iso_only = Reader(s.as_bytes()).starts_iso_time();
    parse_iso(s)
        .or_else(|| parse_http(s))
        .or(iso_only.then_some(f64::NAN))
        .ok_or(UnknownDateFormat)
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn starts_iso_time(mut self) -> bool {
        let date = [4, 2, 2].iter().enumerate().all(|(i, count)| {
            (i == 0 || self.take(b"-").is_some()) && self.digits(*count).is_some()
        });
        date && self.take(b"Tt").is_some()
    }

    fn take(&mut self, wanted: &[u8]) -> Option<u8> {
        let first = *self.0.first().filter(|b| wanted.contains(b))?;
        self.0 = &self.0[1..];
        Some(first)
    }

    fn digits(&mut self, count: usize) -> Option<f64> {
        let (head, rest) = self.0.split_at_checked(count)?;
        let value = head.iter().try_fold(0_u32, |n, b| {
            b.is_ascii_digit().then(|| n * 10 + u32::from(b - b'0'))
        })?;
        self.0 = rest;
        Some(f64::from(value))
    }

    fn word(&mut self, words: &[&str]) -> Option<usize> {
        let (head, rest) = self.0.split_at_checked(3)?;
        let at = words
            .iter()
            .position(|w| head.eq_ignore_ascii_case(w.as_bytes()))?;
        self.0 = rest;
        Some(at)
    }
}

/// `None` when the shape is not one of these; `Some(NaN)` when it is and a field is out of range.
fn parse_iso(s: &str) -> Option<f64> {
    let mut r = Reader(s.as_bytes());
    let year = match r.take(b"+-") {
        None => r.digits(4)?,
        Some(sign) => {
            let year = r.digits(6)?;
            if sign == b'-' && year == 0.0 {
                return Some(f64::NAN);
            }
            if sign == b'-' { -year } else { year }
        }
    };
    let month = if r.take(b"-").is_some() {
        Some(r.digits(2)?)
    } else {
        None
    };
    let day = if month.is_some() && r.take(b"-").is_some() {
        Some(r.digits(2)?)
    } else {
        None
    };
    let full_date = day.is_some();
    let (month, day) = (month.unwrap_or(1.0), day.unwrap_or(1.0));
    let real_day = (1.0..=12.0).contains(&month) && (1.0..=31.0).contains(&day);
    let days = days_from_civil(year, month - 1.0) + day - 1.0;
    let Some(separator) = r.take(b"Tt ") else {
        return r.0.is_empty().then(|| {
            if real_day {
                time_clip(days * DAY_MS)
            } else {
                f64::NAN
            }
        });
    };
    // With a space it is not ISO: JavaScript moves the years 0 to 99 to 1950 to 2049 and guesses at a missing day.
    if separator == b' ' && (year < 100.0 || !full_date) {
        return None;
    }
    let hour = r.digits(2)?;
    r.take(b":")?;
    let minute = r.digits(2)?;
    let mut second = 0.0;
    let mut ms = 0.0;
    if r.take(b":").is_some() {
        second = r.digits(2)?;
        if r.take(b".").is_some() {
            let length = r.0.iter().take_while(|b| b.is_ascii_digit()).count();
            if length == 0 {
                return None;
            }
            let kept: String = r.0[..length]
                .iter()
                .take(3)
                .map(|b| char::from(*b))
                .collect();
            ms = format!("{kept:0<3}").parse().unwrap_or(0.0);
            r.0 = &r.0[length..];
        }
    }
    let mut offset = 0.0;
    let mut real_offset = true;
    if r.take(b"Zz").is_none()
        && let Some(sign) = r.take(b"+-")
    {
        let hours = r.digits(2)?;
        let minutes = if r.0.is_empty() && separator == b' ' {
            0.0
        } else {
            r.take(b":");
            r.digits(2)?
        };
        real_offset = hours < 24.0 && minutes < 60.0;
        if !real_offset && separator == b' ' {
            return None;
        }
        offset = (hours * 60.0 + minutes) * if sign == b'-' { -60_000.0 } else { 60_000.0 };
    }
    if !r.0.is_empty() {
        return None;
    }
    let midnight_after = hour == 24.0 && minute == 0.0 && second == 0.0 && ms == 0.0;
    if !real_day
        || !real_offset
        || (hour > 23.0 && !midnight_after)
        || minute > 59.0
        || second > 59.0
    {
        return Some(f64::NAN);
    }
    Some(time_clip(
        days * DAY_MS + hour * 3_600_000.0 + minute * 60_000.0 + second * 1000.0 + ms - offset,
    ))
}

/// `Fri, 25 Dec 2026 10:00:00 GMT`. The weekday is not checked, as in JavaScript.
fn parse_http(s: &str) -> Option<f64> {
    let mut r = Reader(s.as_bytes());
    r.word(&["sun", "mon", "tue", "wed", "thu", "fri", "sat"])?;
    r.take(b",")?;
    r.take(b" ")?;
    let day = r.digits(2)?;
    r.take(b" ")?;
    let month = u8::try_from(r.word(&MONTHS)?).ok()?;
    r.take(b" ")?;
    let year = r.digits(4)?;
    r.take(b" ")?;
    let hour = r.digits(2)?;
    r.take(b":")?;
    let minute = r.digits(2)?;
    r.take(b":")?;
    let second = r.digits(2)?;
    let in_range = (1.0..=31.0).contains(&day)
        && hour < 24.0
        && minute < 60.0
        && second < 60.0
        && year >= 1000.0;
    if r.0 != b" GMT" || !in_range {
        return None;
    }
    Some(utc(year, f64::from(month), day, hour, minute, second, 0.0))
}

/// Days from 1970-01-01 to the first of a month (0 to 11).
fn days_from_civil(year: f64, month: f64) -> f64 {
    let (year, march_month) = if month < 2.0 {
        (year - 1.0, month + 10.0)
    } else {
        (year, month - 2.0)
    };
    let era = (year / 400.0).floor();
    let year_of_era = year - era * 400.0;
    let day_of_year = ((153.0 * march_month + 2.0) / 5.0).floor();
    let day_of_era = year_of_era * 365.0 + (year_of_era / 4.0).floor()
        - (year_of_era / 100.0).floor()
        + day_of_year;
    era * 146_097.0 + day_of_era - 719_468.0
}
