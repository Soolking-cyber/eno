//! `src/lib/calendar-day.ts`; unit `area:page-iphone_prices_vietnam_csv#1`, note `area-page-iphone_prices_vietnam_csv-1.md`.
//!
//! A calendar day written for a reader. The day is Vietnam's (UTC+7); a bare `YYYY-MM-DD` is taken as written.
//!
//! ⛔ `None` from a `format_…` or from [`long_calendar_date`] means that the TypeScript asks the server's `Intl` here, in a language or
//! a form that `js_compat::intl` does not have. Only pages print those, and pages stay in Next (decision 9).

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::date;

use crate::{i18n_langs::is_mt_language, i18n_portable_words::portable_date};

const EN_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const VN_OFFSET_MS: f64 = 7.0 * 3_600_000.0;
const DAY_MS: f64 = 86_400_000.0;
/// The days of 400 years, after which the calendar repeats.
const CYCLE_DAYS: f64 = 146_097.0;

/// `{ y, m, d }`: months from 1. Nothing says that the day exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ymd {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

/// The number a run of ASCII digits writes.
fn digits(text: &[u8]) -> Option<u32> {
    text.iter().try_fold(0_u32, |n, b| {
        b.is_ascii_digit()
            .then(|| n.saturating_mul(10).saturating_add(u32::from(b - b'0')))
    })
}

/// `vnCalendarDay`. `Date.parse` guesses a day (mostly of 2001) from some texts that are no date here: those
/// `js_compat::date::parse` does not read, and two shapes it calls no date, a year 0001 to 0012 with 13 to 31 where the month
/// belongs (`0004-13`), and the year -000000 without a time or with one after a space.
#[must_use]
pub fn vn_calendar_day(v: &str) -> Option<Ymd> {
    if let &[y0, y1, y2, y3, b'-', m0, m1, b'-', d0, d1] = v.as_bytes()
        && let (Some(y), Some(m), Some(d)) = (
            digits(&[y0, y1, y2, y3]),
            digits(&[m0, m1]),
            digits(&[d0, d1]),
        )
    {
        let y = i32::try_from(y).ok()?;
        return ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some(Ymd { y, m, d });
    }
    let at = date::parse(v).ok()?;
    let fields = date::utc_fields(at + VN_OFFSET_MS)?;
    Some(Ymd {
        y: i32::try_from(fields.year).ok()?,
        m: u32::from(fields.month) + 1,
        d: u32::from(fields.day),
    })
}

/// `realUtcDay`: midnight UTC of the day in milliseconds, `None` for a day that does not exist.
#[must_use]
pub fn real_utc_day(p: Ymd) -> Option<i64> {
    // `date::utc` reads the years 0 to 99 as `Date.UTC` does, so those are counted one cycle later.
    let early = (0..=99).contains(&p.y);
    let year = f64::from(p.y) + if early { 400.0 } else { 0.0 };
    let at = date::utc(
        year,
        f64::from(p.m) - 1.0,
        f64::from(p.d),
        0.0,
        0.0,
        0.0,
        0.0,
    ) - if early { CYCLE_DAYS * DAY_MS } else { 0.0 };
    let fields = date::utc_fields(at)?;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "utc_fields answers only within 8.64e15"
    )]
    let at = at as i64;
    (fields.year == i64::from(p.y)
        && u32::from(fields.month) + 1 == p.m
        && u32::from(fields.day) == p.d)
        .then_some(at)
}

fn en_month(m: u32) -> &'static str {
    let at = usize::try_from(m).ok().and_then(|m| m.checked_sub(1));
    at.and_then(|at| EN_MONTHS.get(at))
        .copied()
        .unwrap_or("undefined")
}

/// `formatCalendarDay`: `8 Oct 2026`, `8/10/2026`, the words of `portableDate`; a value that is no date comes back unchanged.
#[must_use]
pub fn format_calendar_day(v: &str, lang: &str, with_year: bool) -> Option<String> {
    let Some(p) = vn_calendar_day(v) else {
        return Some(v.to_owned());
    };
    if is_mt_language(Some(lang)) {
        if real_utc_day(p).is_none() {
            return Some(v.to_owned());
        }
        return portable_date(lang, with_year.then_some(p.y), p.m, Some(p.d), false)
            .filter(|written| !written.is_empty());
    }
    let Ymd { y, m, d } = p;
    Some(match (lang == "vi", with_year) {
        (true, true) => format!("{d}/{m}/{y}"),
        (true, false) => format!("{d}/{m}"),
        (false, true) => format!("{d} {} {y}", en_month(m)),
        (false, false) => format!("{d} {}", en_month(m)),
    })
}

/// `formatYearMonth`: `2022-09` as `Sep 2022` or `9/2022`; any other value comes back unchanged.
#[must_use]
pub fn format_year_month(v: &str, lang: &str) -> Option<String> {
    let month = match v.as_bytes() {
        &[y0, y1, y2, y3, b'-', m0, m1] => digits(&[y0, y1, y2, y3]).zip(digits(&[m0, m1])),
        _ => None,
    };
    let Some((y, m @ 1..=12)) = month else {
        return Some(v.to_owned());
    };
    if is_mt_language(Some(lang)) {
        return portable_date(lang, i32::try_from(y).ok(), m, None, false)
            .filter(|written| !written.is_empty());
    }
    Some(if lang == "vi" {
        format!("{m}/{y}")
    } else {
        format!("{} {y}", en_month(m))
    })
}

/// `vnIsoDay`: the Vietnam day of an instant, `None` where JavaScript throws.
#[must_use]
pub fn vn_iso_day(at_ms: f64) -> Option<String> {
    let mut iso = date::to_iso_string(date::time_clip(at_ms) + VN_OFFSET_MS)?;
    iso.truncate(10);
    Some(iso)
}

/// `longCalendarDate`: the month spelled out; a value that is no existing day comes back unchanged.
#[must_use]
pub fn long_calendar_date(iso: &str, lang: &str) -> Option<String> {
    let Some(p) = vn_calendar_day(iso).filter(|p| real_utc_day(*p).is_some()) else {
        return Some(iso.to_owned());
    };
    portable_date(lang, Some(p.y), p.m, Some(p.d), true).filter(|written| !written.is_empty())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use serde_json::{Value, json};

    use super::*;

    /// What `oracle/days.ts` recorded from TypeScript. `intl` marks an answer that came out of `Intl.DateTimeFormat`.
    const RECORDED: [&str; 2] = [
        include_str!("../tests/fixtures/area-page-iphone_prices_vietnam_csv-1-days-1.jsonl"),
        include_str!("../tests/fixtures/area-page-iphone_prices_vietnam_csv-1-days-2.jsonl"),
    ];

    /// The texts `Date.parse` guesses a day from and `js_compat::date::parse` does not read.
    const GUESSED: [&str; 10] = [
        " 2026-10-08",
        "12",
        "2022-09\n",
        "2022-09 ",
        "2022-9",
        "2026-10-08\n",
        "2026-10-08 ",
        "2026-10-8",
        "October 8, 2026",
        "２０２６-10-08",
    ];

    /// The texts `Date.parse` guesses a day from and `js_compat::date::parse` calls no date.
    const GUESSED_PAST_NAN: [&str; 5] = [
        "-000000-05",
        "-000000-05-04",
        "-000000-06-17 22:48:46Z",
        "0001-31",
        "0004-13",
    ];

    #[test]
    fn answers_as_typescript() {
        let recorded = std::env::var("CALENDAR_DAY_FULL").map_or_else(
            |_| RECORDED.concat(),
            |path| std::fs::read_to_string(path).unwrap(),
        );
        let (mut seen, mut intl) = (0, 0);
        let mut guessed = std::collections::BTreeSet::new();
        for line in recorded.lines() {
            let c: Value = serde_json::from_str(line).unwrap();
            seen += 1;
            if c["f"] == "iso" {
                let at = c["at"].as_f64().unwrap_or(f64::NAN);
                assert_eq!(json!(vn_iso_day(at)), c["out"], "{line}");
                continue;
            }
            if c["f"] == "real" {
                let part = |name: &str| c[name].as_i64().unwrap();
                let p = Ymd {
                    y: i32::try_from(part("y")).unwrap(),
                    m: u32::try_from(part("m")).unwrap(),
                    d: u32::try_from(part("d")).unwrap(),
                };
                assert_eq!(json!(real_utc_day(p)), c["out"], "{line}");
                continue;
            }
            let v = c["v"].as_str().unwrap();
            let lang = c["lang"].as_str().unwrap_or("");
            // A text js-compat does not read is no date here (note, "Answered"). `formatYearMonth` parses no date.
            let past_nan = GUESSED_PAST_NAN.contains(&v);
            if past_nan {
                assert!(date::parse(v).is_ok_and(f64::is_nan), "{v}");
            }
            if c["f"] != "month"
                && vn_calendar_day(v).is_none()
                && (past_nan || date::parse(v).is_err())
            {
                let (got, want) = match c["f"].as_str().unwrap() {
                    "day" => (Value::Null, Value::Null),
                    "long" => (json!(long_calendar_date(v, lang)), json!(v)),
                    _ => (
                        json!(format_calendar_day(v, lang, c["year"] != false)),
                        json!(v),
                    ),
                };
                assert_eq!(got, want, "{line}");
                if c["f"] == "day" && !c["out"].is_null() {
                    guessed.insert(v.to_owned());
                }
                continue;
            }
            let got = match c["f"].as_str().unwrap() {
                "day" => {
                    let got = vn_calendar_day(v).map(|p| json!({"y": p.y, "m": p.m, "d": p.d}));
                    assert_eq!(json!(got), c["out"], "{line}");
                    continue;
                }
                "format" => format_calendar_day(v, lang, c["year"] != false),
                "month" => format_year_month(v, lang),
                "long" => long_calendar_date(v, lang),
                other => panic!("{other}"),
            };
            if c["intl"] == true {
                intl += 1;
                assert_eq!(got, None, "{line}");
            } else {
                assert_eq!(json!(got), c["out"], "{line}");
            }
        }
        assert!(seen > 500 && intl > 50, "{seen} {intl}");
        let listed = GUESSED.iter().chain(&GUESSED_PAST_NAN);
        assert_eq!(guessed, listed.map(|v| (*v).to_owned()).collect());
    }
}
