//! `src/lib/teachers/job-dms/facts.ts`; unit `shared:lib/teachers/job-dms#3`, note `shared-lib_teachers_job-dms-3.md`.
//!
//! One job post: ready, held or dropped. A post is offered to teachers only when nothing makes it unsafe or a dead end; every hold is
//! a reason a message would mislead.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::teachers_job_dms_constants::{JOB_DM_RULES, JobSource};
use eno_db::DbTime;
use js_compat::date;
use serde::Serialize;
use serde_json::Value;

use crate::job_dms_extract::{JobKind, Part, Poster, RuleFacts};

pub(crate) const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;
/// How long before a lesson a cover is still worth offering: a teacher has to see it, reply and travel.
pub(crate) const COVER_LEAD_MS: i64 = HOUR_MS;
const TOO_OLD_DAYS: i64 = 14;
const WEEKDAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/// The hours in Vietnam between which a part of the day runs.
const fn hours(part: Part) -> (u8, u8) {
    match part {
        Part::Am => (7, 12),
        Part::Pm => (12, 17),
        Part::Eve => (17, 21),
    }
}

#[derive(Clone, Debug)]
pub struct PostMeta<'a> {
    pub source: JobSource,
    pub posted_at: Option<DbTime>,
    pub received_at: DbTime,
    pub group_public: Option<bool>,
    pub url: Option<&'a str>,
    pub apply_text: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ready,
    Held,
    Dropped,
}

impl Verdict {
    /// As `ExternalJobPost.status` has it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Held => "held",
            Self::Dropped => "dropped",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub status: Verdict,
    /// `run.ts` picks posts by these spellings, also in the database.
    pub reason: Option<String>,
    /// After this the post is no longer offered.
    pub expires_at: DbTime,
}

/// How an enum of the extraction is written in the stored facts.
pub(crate) fn word<T: Serialize>(value: T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(word)) => word,
        _ => String::new(),
    }
}

/// A text that is there and not empty.
pub(crate) fn filled(s: Option<&str>) -> Option<&str> {
    s.filter(|s| !s.is_empty())
}

/// 00:00 UTC of `YYYY-MM-DD`, read as JavaScript does: 30 February is 2 March, and a 13th month is no date.
fn midnight(day: &str) -> Option<i64> {
    let ms = date::parse(&format!("{day}T00:00:00.000Z")).ok()?;
    // A time JavaScript can hold is a whole number far below 2^53.
    ms.is_finite().then_some(ms as i64)
}

/// The hour in Vietnam on the day with this [`midnight`].
fn hour_of(midnight: i64, hour: u8) -> i64 {
    midnight + (i64::from(hour) - 7) * HOUR_MS
}

/// [`midnight`] of the day it is in Vietnam.
fn vn_midnight(at: DbTime) -> i64 {
    let ms = at.millis() + 7 * HOUR_MS;
    ms - ms.rem_euclid(DAY_MS)
}

fn day_text(midnight: i64) -> String {
    let text = date::to_iso_string(midnight as f64).unwrap_or_default();
    text.chars().take(10).collect()
}

/// A Vietnam date at an hour. None if it is no date: no time is before or after it.
#[must_use]
pub fn vn_at(day: &str, hour: u8) -> Option<DbTime> {
    DbTime::from_millis(hour_of(midnight(day)?, hour))
}

/// Today's date in Vietnam.
pub(crate) fn vn_date(at: DbTime) -> String {
    day_text(vn_midnight(at))
}

/// The day of [`lesson_date_of`], as its [`midnight`].
fn lesson_midnight(posted: DbTime, part: Part, hour: Option<u8>) -> Option<i64> {
    let today = vn_midnight(posted);
    let posted = posted.millis();
    let (still_ahead, over) = if let Some(hour) = hour {
        let lesson = hour_of(today, hour);
        (lesson - COVER_LEAD_MS, lesson + 3 * HOUR_MS)
    } else {
        let (start, end) = hours(part);
        (hour_of(today, start), hour_of(today, end))
    };
    if posted < still_ahead {
        Some(today)
    } else {
        (posted >= over).then_some(today + DAY_MS)
    }
}

/// The day of a cover that names an hour or a part of the day and no date. With an hour: the day of the post while the lesson is at least
/// an hour ahead, none from then until three hours after it ("cover needed at 6pm" at 18:05 is tonight's no-show), the next day after
/// that. With a part only: the day of the post while it is ahead, none while it runs, the next day once it is over.
#[must_use]
pub fn lesson_date_of(posted: DbTime, part: Part, hour: Option<u8>) -> Option<String> {
    lesson_midnight(posted, part, hour).map(day_text)
}

/// The weekday of [`lesson_date_of`].
#[must_use]
pub fn lesson_day_of(posted: DbTime, part: Part, hour: Option<u8>) -> Option<&'static str> {
    let day = lesson_midnight(posted, part, hour)?.div_euclid(DAY_MS);
    // 1 January 1970 was a Thursday.
    let weekday = usize::try_from((day + 4).rem_euclid(7)).ok()?;
    WEEKDAYS.get(weekday).copied()
}

/// A cover is worth offering only before its lesson: until an hour before a stated time, else until its part of the day begins.
fn expiry_of(f: &RuleFacts, m: &PostMeta<'_>) -> DbTime {
    let posted = m.posted_at.unwrap_or(m.received_at);
    let undated = posted.millis() + JOB_DM_RULES.cover_undated_hours * HOUR_MS;
    let ms = match (f.kind, &f.schedule) {
        (JobKind::CoverRequest, Some(s)) => {
            // For a text that is no date JavaScript has no expiry, and could not store that; here it is as if none was given.
            let date = filled(s.date.as_deref()).and_then(midnight);
            match (date, s.hour, s.part) {
                (Some(day), Some(hour), _) => hour_of(day, hour) - COVER_LEAD_MS,
                (Some(day), None, Some(part)) => hour_of(day, hours(part).0),
                (Some(day), None, None) => day + DAY_MS - 7 * HOUR_MS - 1,
                (None, hour, Some(part)) => match (lesson_midnight(posted, part, hour), hour) {
                    // Too late to offer: over now.
                    (None, _) => posted.millis(),
                    (Some(day), Some(hour)) => hour_of(day, hour) - COVER_LEAD_MS,
                    (Some(day), None) => hour_of(day, hours(part).0),
                },
                (None, _, None) => undated,
            }
        }
        (JobKind::CoverRequest, None) => undated,
        _ => posted.millis() + JOB_DM_RULES.job_fresh_days * DAY_MS,
    };
    DbTime::from_millis(ms).unwrap_or(posted)
}

/// What becomes of a post, from the rules' reading of it. The first reason counts.
#[must_use]
pub fn decide(f: &RuleFacts, m: &PostMeta<'_>, now: DbTime) -> Decision {
    let expires_at = expiry_of(f, m);
    let (status, reason) = match (drop_reason(f, m, expires_at, now), hold_reason(f, m)) {
        (Some(reason), _) => (Verdict::Dropped, Some(reason)),
        (None, Some(reason)) => (Verdict::Held, Some(reason)),
        (None, None) => (Verdict::Ready, None),
    };
    Decision {
        status,
        reason,
        expires_at,
    }
}

fn drop_reason(f: &RuleFacts, m: &PostMeta<'_>, expires_at: DbTime, now: DbTime) -> Option<String> {
    let too_old = |posted: DbTime| now.millis() - posted.millis() > TOO_OLD_DAYS * DAY_MS;
    if let Some(deny) = f.deny {
        return Some(format!("deny:{}", word(deny)));
    }
    // "Other" for every source: a "Sales Executive" alert is not a teaching job.
    if matches!(f.kind, JobKind::JobSeeker | JobKind::Other) {
        return Some(format!("kind:{}", word(f.kind)));
    }
    let reason = if f.places.is_empty() {
        "no-place"
    } else if expires_at.millis() <= now.millis() {
        "expired"
    } else if m.posted_at.is_some_and(too_old) {
        "too-old"
    } else {
        return None;
    };
    Some(reason.to_owned())
}

fn hold_reason(f: &RuleFacts, m: &PostMeta<'_>) -> Option<String> {
    let cover = f.kind == JobKind::CoverRequest;
    let facebook = m.source == JobSource::Fb;
    // It could be months old and look new.
    if facebook && m.posted_at.is_none() {
        return Some("undated".to_owned());
    }
    if let Some(mention) = f.mention {
        return Some(format!("mention:{}", word(mention)));
    }
    if cover && !matches!(f.poster, Poster::School | Poster::Agency) {
        return Some(format!("cover-poster:{}", word(f.poster)));
    }
    let no_link = filled(m.url).is_none();
    let reason = if cover && f.city_only {
        "cover-hcmc-no-district"
    } else if m.source != JobSource::Intake && no_link {
        "no-link"
    } else if facebook && m.group_public == Some(false) {
        "group-private"
    } else if facebook && m.group_public.is_none() {
        "group-privacy-unknown"
    } else if m.source == JobSource::Intake && filled(m.apply_text).is_none() {
        "no-apply-path"
    } else {
        return None;
    };
    Some(reason.to_owned())
}

#[cfg(test)]
#[path = "job_dms_facts_tests.rs"]
pub(crate) mod tests;
