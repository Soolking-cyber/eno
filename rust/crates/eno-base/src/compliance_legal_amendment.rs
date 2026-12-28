//! `src/lib/compliance/legal-amendment.ts`; unit `shared:lib/compliance#1`, note `shared-lib_compliance-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use js_compat::date::utc;
use serde::Serialize;

/// The dates of an amendment as the legal pages write them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AmendedDates {
    pub published_vi: String,
    pub published_en: String,
    pub in_force_vi: String,
    pub in_force_en: String,
}

/// The text that is no `YYYY-MM-DD`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotIso(pub String);

impl fmt::Display for NotIso {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "legal-amendment: not an ISO date: {}", self.0)
    }
}

impl std::error::Error for NotIso {}

/// When a legal text was changed. `immediate`: in force on the day it was published, by the owner's decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegalAmendment {
    pub published: &'static str,
    pub in_force: &'static str,
    pub immediate: bool,
}

const fn at_once(day: &'static str) -> LegalAmendment {
    LegalAmendment {
        published: day,
        in_force: day,
        immediate: true,
    }
}

/// The terms.
pub const LEGAL_AMENDMENT: LegalAmendment = at_once("2026-11-29");
/// The operating regulations.
pub const REGULATIONS_AMENDMENT: LegalAmendment = at_once("2026-12-09");
/// The list of prohibited goods.
pub const PROHIBITED_AMENDMENT: LegalAmendment = at_once("2026-10-15");
const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// Clear days between publication and force.
pub const MIN_NOTICE_DAYS: i64 = 5;

/// Year, month and day as written: `2026-13-40` passes, as in TypeScript.
fn parts(iso: &str) -> Result<[u32; 3], NotIso> {
    let all = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let mut parts = iso.splitn(3, '-');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(y), Some(m), Some(d)) if all(y, 4) && all(m, 2) && all(d, 2) => {
            // Digits only: they cannot fail.
            Ok([y, m, d].map(|part| part.parse().unwrap_or(0)))
        }
        _ => Err(NotIso(iso.to_owned())),
    }
}

/// `09/12/2026`
///
/// # Errors
/// Not `YYYY-MM-DD`.
pub fn date_vi(iso: &str) -> Result<String, NotIso> {
    let [y, m, d] = parts(iso)?;
    Ok(format!("{d:02}/{m:02}/{y}"))
}

/// `9 December 2026`
///
/// # Errors
/// Not `YYYY-MM-DD`.
pub fn date_en(iso: &str) -> Result<String, NotIso> {
    let [y, m, d] = parts(iso)?;
    let month = (m as usize)
        .checked_sub(1)
        .and_then(|at| MONTHS_EN.get(at))
        .unwrap_or(&"undefined");
    Ok(format!("{d} {month} {y}"))
}

/// # Errors
/// A date that is not `YYYY-MM-DD`.
pub fn amended_dates(a: &LegalAmendment) -> Result<AmendedDates, NotIso> {
    Ok(AmendedDates {
        published_vi: date_vi(a.published)?,
        published_en: date_en(a.published)?,
        in_force_vi: date_vi(a.in_force)?,
        in_force_en: date_en(a.in_force)?,
    })
}

/// # Errors
/// A date that is not `YYYY-MM-DD`.
pub fn days_between(from: &str, to: &str) -> Result<i64, NotIso> {
    let from = day_number(parts(from)?);
    Ok(day_number(parts(to)?) - from)
}

/// Days since 1970 of a date as `Date.UTC` reads it: a month or a day too many runs over, and a year below 100 is one of the 1900s.
#[allow(clippy::cast_possible_truncation)] // Whole days of four-digit years.
fn day_number([y, m, d]: [u32; 3]) -> i64 {
    let [y, m, d] = [y, m, d].map(f64::from);
    (utc(y, m - 1.0, d, 0.0, 0.0, 0.0, 0.0) / 86_400_000.0) as i64
}

/// Why these dates cannot be. A date that is none is said too.
#[must_use]
pub fn amendment_dates_problem(a: &LegalAmendment) -> Option<String> {
    let (published, in_force) = (a.published, a.in_force);
    let gap = match days_between(published, in_force) {
        Ok(gap) => gap,
        Err(error) => return Some(error.to_string()),
    };
    if a.immediate {
        return (gap != 0).then(|| {
            format!("an immediate amendment is in force on its publication day: inForce {in_force} must equal published {published}")
        });
    }
    (gap <= MIN_NOTICE_DAYS).then(|| {
        format!(
            "in force {in_force} is only {gap} day(s) after publication {published}; at least {} are needed for {MIN_NOTICE_DAYS} clear days' notice (or an owner-decided immediate: true with equal dates)",
            MIN_NOTICE_DAYS + 1
        )
    })
}
