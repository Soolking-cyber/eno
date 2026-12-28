//! What a post is, how much work it is and who wrote it.

use js_compat::number::from_text;

use super::pattern::{Units, after, cut, group};
use super::requirements::Clauses;
use super::{Employment, JobKind, Pay, PayUnit, Poster, patterns as p};

/// The text without assistants and without jobs about teachers: "Hiring Teacher Assistants" names no teacher.
fn names_a_teacher(t: &Units) -> bool {
    let t = p::ABOUT_TEACHERS_PHRASE.blank(&p::ASSISTANT_PHRASE.blank(t));
    p::TEACHER_NOUN.test(&t)
}

fn other_subject_only(t: &Units) -> bool {
    p::OTHER_ACTIVITY.test(t) && !p::ENGLISH_NAMED.test(t)
}

fn vietnamese_teaching(t: &Units) -> bool {
    p::VIETNAMESE_TAUGHT.test(t) && !p::ENGLISH_CLASS.test(t)
}

fn unpaid(t: &Units) -> bool {
    p::VOLUNTEER.test(t) && !p::PAID_CUE.test(t)
}

/// `readKind`. `listing`: the text is a job by construction, so it needs no hiring words.
pub fn read_kind(t: &Units, listing: bool) -> JobKind {
    if listing {
        return if !names_a_teacher(t)
            || p::NON_TEACHING_ROLE.test(t)
            || other_subject_only(t)
            || vietnamese_teaching(t)
            || unpaid(t)
        {
            JobKind::Other
        } else if p::COVER.test(t) {
            JobKind::CoverRequest
        } else {
            JobKind::JobOffer
        };
    }
    if p::NOT_AN_OFFER_HEAD.test(cut(t, 0, 200)) || p::POST_A_JOB.test(t) {
        return JobKind::Other;
    }
    let employer = p::EMPLOYER_VOICE.test(t);
    if !employer && p::SEEKER.test(t) {
        return JobKind::JobSeeker;
    }
    if (p::ASSISTANT_ONLY.test(t) || p::NON_TEACHING_ROLE.test(t)) && !names_a_teacher(t) {
        return JobKind::Other;
    }
    if other_subject_only(t) {
        return JobKind::Other;
    }
    // Three hashtags are news or an opinion.
    if !employer && (p::DISCUSSION.test(t) || p::HASHTAG.all(t).nth(2).is_some()) {
        return JobKind::Other;
    }
    let teach = p::TEACHER_NOUN.test(t) || p::TEACH_SUBJECT.test(t);
    if p::COVER.test(t) && (teach || p::CLASS_WORD.test(t)) {
        return JobKind::CoverRequest;
    }
    if !teach || vietnamese_teaching(t) || unpaid(t) {
        return JobKind::Other;
    }
    if employer || p::HIRING_CUE.test(t) {
        JobKind::JobOffer
    } else {
        JobKind::Other
    }
}

/// `Number(s.replace(',', '.'))`.
fn decimal(s: &str) -> f64 {
    from_text(&s.replacen(',', ".", 1))
}

fn weekday(name: &str) -> i32 {
    const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    (0..)
        .zip(DAYS)
        .find(|(_, day)| name.starts_with(day))
        .map_or(-1, |(i, _)| i)
}

/// A stated week of so many days or more ("Monday to Friday").
fn stated_week(t: &Units, days: i32) -> bool {
    p::DAY_RANGE.all(t).any(|m| {
        let day = |i| group(t, &m, i).map_or(-1, |name| weekday(&name));
        (day(2) - day(1) + 7) % 7 + 1 >= days
    })
}

/// A stated working day of six hours or more. Only clock times: "3-5" is none.
fn full_day(t: &Units) -> bool {
    p::TIME_SPAN.all(t).any(|m| {
        let g = |i| group(t, &m, i);
        let number = |i| g(i).map_or(0.0, |s| from_text(&s));
        let pm = |i| {
            m.group(i)
                .is_some_and(|r| p::PM_WORD.test(cut(t, r.start, r.end)))
        };
        let there = |i: usize| m.group(i).is_some();
        if ![2, 3, 4, 6, 7, 8].into_iter().any(there) {
            return false;
        }
        // "2.5h - 3h / day" is a duration.
        if p::DURATION_AFTER.test(after(t, m.end(), 16)) {
            return false;
        }
        let a0 = number(1) + number(2) / 60.0;
        let b0 = number(5) + number(6) / 60.0;
        let (mut a, mut b) = (a0, b0);
        if pm(4) && a < 12.0 {
            a += 12.0;
        }
        if pm(8) && b < 12.0 {
            b += 12.0;
            if !there(4) && a0 < 12.0 && a0 <= b0 {
                a += 12.0;
            }
        } else if !there(8) && !there(3) && !there(7) && b < a && b + 12.0 > a {
            // "8:00 - 5:00" is the afternoon's 5; an "h" time has 24 hours.
            b += 12.0;
        }
        a <= 24.0 && b <= 24.0 && b > a && b - a >= 6.0
    })
}

fn monthly_wage(pay: Option<&Pay>) -> bool {
    pay.is_some_and(|pay| pay.unit == PayUnit::Month && pay.max >= 15_000_000)
}

/// Three days a week or fewer, or three hours a day or fewer, of teaching.
fn short_week(t: &Units, clauses: &Clauses, pay: Option<&Pay>) -> bool {
    if p::FULL_TIME_WORD.test(t) {
        return false;
    }
    let teaching = |at: usize, end: usize| {
        let (from, to) = clauses.around(at, end);
        !p::NOT_THE_TEACHING.test(cut(t, from, to))
    };
    if !stated_week(t, 4) && p::SHORT_DAYS.all(t).any(|m| teaching(m.start(), m.end())) {
        return true;
    }
    if p::CONTRACT_TERM.test(t) || p::OFFICE_HOURS.test(t) || full_day(t) || monthly_wage(pay) {
        return false;
    }
    p::SHORT_DAY.all(t).any(|m| {
        group(t, &m, 1).is_some_and(|hours| decimal(&hours) <= 3.0) && teaching(m.start(), m.end())
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Week {
    Part,
    Either,
    Full,
}

/// The hours or lessons a week.
fn weekly(t: &Units) -> Option<Week> {
    let mut out = None;
    for m in p::WEEKLY.all(t) {
        let number = |i| group(t, &m, i).map(|s| decimal(&s));
        let lo = number(1).unwrap_or(f64::NAN);
        let hi = number(2).unwrap_or(lo);
        let hours = m
            .group(3)
            .is_some_and(|r| p::HOURS_WORD.test(cut(t, r.start, r.end)));
        if hours && lo >= 35.0 {
            return Some(Week::Full);
        }
        if if hours { hi <= 20.0 } else { hi < 15.0 } {
            out = out.or(Some(Week::Part));
        } else {
            out = Some(Week::Either);
        }
    }
    out
}

/// `readEmployment`. `pay`: what `read_pay` found in the same text.
pub fn read_employment(
    t: &Units,
    clauses: &Clauses,
    pay: Option<&Pay>,
    kind: JobKind,
) -> Vec<Employment> {
    let week = weekly(t);
    let part_time =
        short_week(t, clauses, pay) || week == Some(Week::Part) || p::PART_TIME_WORD.test(t);
    // Evening and weekend classes: beside a stated week a full-time centre's schedule too, else the whole job.
    let some_classes = p::EVENING_CLASSES.test(t);
    let classes_only = some_classes && !stated_week(t, 4);
    let full_time = p::FULL_TIME_WORD.test(t)
        || week == Some(Week::Full)
        || (!part_time
            && !classes_only
            && (week == Some(Week::Either)
                || p::CONTRACT_TERM.test(t)
                || (stated_week(t, 5) && full_day(t))
                || p::WEEKDAYS.test(t)));
    [
        (kind == JobKind::CoverRequest, Employment::Cover),
        (full_time, Employment::FullTime),
        (
            part_time || some_classes || week == Some(Week::Either),
            Employment::PartTime,
        ),
        (p::PRIVATE_LESSONS.test(t), Employment::Private),
        (p::ONLINE_WORK.test(t), Employment::Online),
    ]
    .into_iter()
    .filter_map(|(stated, employment)| stated.then_some(employment))
    .collect()
}

/// `readPoster`.
pub fn read_poster(t: &Units) -> Poster {
    if p::TEACHER_SWAP.test(t) {
        Poster::Teacher
    } else if p::PARENT.test(t) {
        Poster::Parent
    } else if p::AGENCY.test(t) {
        Poster::Agency
    } else if p::SCHOOL.test(t) || p::WE_ARE.test(t) {
        Poster::School
    } else {
        Poster::Unknown
    }
}
