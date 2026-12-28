//! `src/lib/teachers/job-dms/gates.ts`; unit `shared:lib/teachers/job-dms#3`, note `shared-lib_teachers_job-dms-3.md`.
//!
//! Does this job fit this teacher, from what both sides stated? What a post does not state never blocks; pay is compared only when both
//! give a figure.
//!
//! ⛔ Never by gender, age, race or nationality: posts that ask for them are refused before this, and "native speaker" is the teacher's
//! own `englishLevel`.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::teachers_cover::cover_area_filter_keys;
use eno_base::teachers_places::{ANYWHERE, ONLINE, is_hcmc_district, work_in_filter_keys};
use eno_db::DbTime;
use serde::Deserialize;

use crate::job_dms_extract::{
    Employment, JobKind, Need, Pay, PayUnit, Requirements, Schedule, language_names,
};
use crate::job_dms_facts::{
    COVER_LEAD_MS, HOUR_MS, filled, lesson_date_of, lesson_day_of, vn_at, vn_date, word,
};

/// A job from any source.
#[derive(Clone, Debug)]
pub struct MatchJob {
    /// The ledger's key: `post:<id>` or `listing:<id>`.
    pub key: String,
    /// An offer or a cover request, nothing else.
    pub kind: JobKind,
    pub employment: Vec<Employment>,
    pub places: Vec<String>,
    pub pay: Option<Pay>,
    pub schedule: Option<Schedule>,
    pub age_groups: Vec<String>,
    pub subjects: Vec<String>,
    /// The other languages it teaches, with the subject `other-language`.
    pub languages: Vec<String>,
    pub requirements: Requirements,
    pub posted_at: DbTime,
    /// `in-vietnam`: the owner sends this job to every teacher living in Vietnam (`JOB_DM_BROADCAST`).
    pub audience: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fit {
    pub ok: bool,
    /// Ranks the jobs that fit; it never makes a refused one fit.
    pub score: i32,
    pub reasons: Vec<&'static str>,
    /// What the message must say, or a soft mismatch.
    pub notes: Vec<&'static str>,
    /// The gate that refused it.
    pub blocker: Option<String>,
}

/// The columns of `TeacherProfile` the gates read; never a name or a contact.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchTeacher {
    pub profile_id: String,
    pub lives_in: Option<String>,
    pub current_city: String,
    pub teach_areas: Vec<String>,
    pub job_types: Vec<String>,
    pub age_groups: Vec<String>,
    pub subjects: Vec<String>,
    /// The other languages the teacher teaches, as the profile has them.
    #[serde(default)]
    pub teach_languages: Vec<String>,
    pub english_level: Option<String>,
    pub degree_level: Option<String>,
    /// Types only, `tefl` or `celta`.
    pub certificates: Vec<String>,
    pub years_experience: i32,
    /// Millions of VND a month.
    pub expected_salary_m: Option<f64>,
    /// Open for cover lessons under the present consent.
    pub cover_usable: bool,
    pub cover_areas: Vec<String>,
    pub cover_slots: Vec<String>,
    pub cover_rate_vnd: Option<i32>,
}

const CERTIFICATES_THAT_COUNT: [&str; 6] = [
    "tefl",
    "tesol",
    "celta",
    "delta",
    "pgce",
    "teaching-license",
];
const DEGREES_THAT_COUNT: [&str; 3] = ["bachelor", "master", "phd"];
const OTHER_LANGUAGE: &str = "other-language";
/// Subjects a teacher must have named: an IELTS class is not a general English class.
const HARD_SUBJECTS: [&str; 5] = [
    "ielts",
    "toefl-toeic",
    "business-english",
    "stem",
    OTHER_LANGUAGE,
];
/// Who teaches only these gets no general English job.
const SPECIALIST_ONLY: [&str; 3] = ["ielts", "stem", OTHER_LANGUAGE];

fn has(list: &[String], value: &str) -> bool {
    list.iter().any(|v| v == value)
}

/// The most specific places of a job that are not online: its districts of Ho Chi Minh City if it names any, else all.
#[must_use]
pub fn specific_places(places: &[String]) -> Vec<&str> {
    let mut places: Vec<&str> = places
        .iter()
        .map(String::as_str)
        .filter(|p| *p != ONLINE)
        .collect();
    if places.iter().any(|p| is_hcmc_district(p)) {
        places.retain(|p| is_hcmc_district(p));
    }
    places
}

/// Whether the job fits the teacher, how well, and if not, why.
#[must_use]
pub fn fit(t: &MatchTeacher, job: &MatchJob, now: DbTime) -> Fit {
    fit_with(t, job, now, language_names)
}

/// [`fit`] with `languageNames` (the file of another unit) handed in.
fn fit_with(
    t: &MatchTeacher,
    job: &MatchJob,
    now: DbTime,
    language_names: fn(&str) -> Vec<String>,
) -> Fit {
    let mut found = Found::default();
    match found.judge(t, job, now, language_names) {
        Ok(score) => Fit {
            ok: true,
            score,
            reasons: found.reasons,
            notes: found.notes,
            blocker: None,
        },
        Err(blocker) => Fit {
            ok: false,
            score: 0,
            reasons: found.reasons,
            notes: found.notes,
            blocker: Some(blocker),
        },
    }
}

/// What the gates passed so far found.
#[derive(Default)]
struct Found {
    reasons: Vec<&'static str>,
    notes: Vec<&'static str>,
}

/// `Err` names the gate.
type Gate = Result<(), String>;

fn refuse<T>(gate: &str) -> Result<T, String> {
    Err(gate.to_owned())
}

impl Found {
    fn judge(
        &mut self,
        t: &MatchTeacher,
        job: &MatchJob,
        now: DbTime,
        language_names: fn(&str) -> Vec<String>,
    ) -> Result<i32, String> {
        let cover = job.kind == JobKind::CoverRequest;
        // Where they live is the only test of a job for everyone; it comes first in the message.
        if job.audience.as_deref() == Some("in-vietnam") && !cover {
            if !lives_in_vietnam(t) {
                return refuse("not-in-vietnam");
            }
            self.reasons.push("everyone-in-vietnam");
            return Ok(100);
        }
        if !cover {
            kind_of_work(t, job)?;
        } else if !t.cover_usable {
            return refuse("not-open-for-cover");
        }
        self.place(t, job, cover)?;
        if let (true, Some(schedule)) = (cover, &job.schedule) {
            self.time(t, schedule, job.posted_at, now)?;
        }
        self.requirements(t, &job.requirements)?;
        self.pupils_and_subjects(t, job, language_names)?;
        let pay_known = self.pay(t, job, cover)?;
        Ok(self.score(pay_known, now.millis() - job.posted_at.millis()))
    }

    fn place(&mut self, t: &MatchTeacher, job: &MatchJob, cover: bool) -> Gate {
        let places = specific_places(&job.places);
        let online_teacher = has(&t.teach_areas, ONLINE);
        // Also a job in a place or online, for a teacher who teaches online. Such a teacher may live anywhere.
        if has(&job.places, ONLINE) && (places.is_empty() || online_teacher) {
            if !online_teacher {
                return refuse("not-online");
            }
            self.reasons.push("online");
            return Ok(());
        }
        if places.is_empty() {
            return refuse("no-place");
        }
        let r = &job.requirements;
        let full_time = job.employment.contains(&Employment::FullTime);
        if t.lives_in.as_deref() == Some("abroad")
            && (cover || !full_time || !r.abroad_ok || r.in_vietnam)
        {
            return refuse("teacher-abroad");
        }
        // The areas a school's own filter would look in.
        let (areas, keys, gate): (_, fn(&str) -> Vec<String>, _) = if cover {
            (&t.cover_areas, cover_area_filter_keys, "cover-area")
        } else {
            (&t.teach_areas, work_in_filter_keys, "place")
        };
        let reached = |place: &&str| keys(place).iter().any(|key| has(areas, key));
        let Some(place) = places.into_iter().find(reached) else {
            return refuse(gate);
        };
        let exact = has(&t.teach_areas, place);
        self.reasons
            .push(if is_hcmc_district(place) && (cover || exact) {
                "district"
            } else if !cover && !exact && has(&t.teach_areas, ANYWHERE) {
                "anywhere"
            } else {
                "city"
            });
        if r.in_vietnam && !lives_in_vietnam(t) {
            return refuse("must-be-in-vietnam");
        }
        Ok(())
    }

    /// When a cover lesson is.
    fn time(&mut self, t: &MatchTeacher, s: &Schedule, posted: DbTime, now: DbTime) -> Gate {
        let date = filled(s.date.as_deref());
        let stated_day = filled(s.day.as_deref());
        // A time and no day is for the day `job_dms_facts` reads it as, never for any day.
        let day = match (&s.day, s.part) {
            (None, Some(part)) => lesson_day_of(posted, part, s.hour),
            _ => stated_day,
        };
        if s.part.is_some() && date.is_none() && day.is_none() {
            return refuse("cover-too-late");
        }
        if let (Some(date), Some(hour)) = (date, s.hour)
            && vn_at(date, hour).is_some_and(|at| now.millis() >= at.millis() - COVER_LEAD_MS)
        {
            return refuse("cover-too-late");
        }
        let lesson = match (date, stated_day, s.part) {
            (Some(date), ..) => Some(date.to_owned()),
            (None, None, Some(part)) => lesson_date_of(posted, part, s.hour),
            _ => None,
        };
        if lesson.is_some_and(|date| date < vn_today(now)) {
            return refuse("cover-in-the-past");
        }
        if day.is_none() && s.part.is_none() {
            return Ok(());
        }
        let starts = day.map(|day| format!("{day}-")).unwrap_or_default();
        let ends = s.part.map(|part| format!("-{}", word(part)));
        let ends = ends.unwrap_or_default();
        let free = |slot: &String| slot.starts_with(&starts) && slot.ends_with(&ends);
        if !t.cover_slots.iter().any(free) {
            return refuse("cover-slot");
        }
        self.reasons.push("free-then");
        Ok(())
    }

    fn requirements(&mut self, t: &MatchTeacher, r: &Requirements) -> Gate {
        let level = t.english_level.as_deref();
        let native = level == Some("native");
        self.need(r.native, native, "native", "native-preferred")?;
        if r.native == Need::Required {
            self.notes.push("native-asked");
        }
        let degree = t.degree_level.as_deref();
        let degree = degree.is_some_and(|d| DEGREES_THAT_COUNT.contains(&d));
        self.need(r.degree, degree, "degree", "degree-preferred")?;
        let mut certificates = t.certificates.iter().map(String::as_str);
        let certificate = certificates.any(|c| CERTIFICATES_THAT_COUNT.contains(&c));
        self.need(r.tefl, certificate, "certificate", "certificate-preferred")?;
        if r.min_years
            .is_some_and(|years| t.years_experience < i32::from(years))
        {
            return refuse("experience");
        }
        // "Fluent" is about C1, and null was never asked: only the lowest level is refused.
        if r.proficiency == Some(Need::Required) && level == Some("working") {
            return refuse("english-level");
        }
        Ok(())
    }

    fn need(&mut self, need: Need, met: bool, gate: &str, note: &'static str) -> Gate {
        match need {
            Need::Required if !met => return refuse(gate),
            Need::Preferred if !met => self.notes.push(note),
            _ => {}
        }
        Ok(())
    }

    fn pupils_and_subjects(
        &mut self,
        t: &MatchTeacher,
        job: &MatchJob,
        language_names: fn(&str) -> Vec<String>,
    ) -> Gate {
        if !job.age_groups.is_empty() && !t.age_groups.is_empty() {
            if !job.age_groups.iter().any(|a| has(&t.age_groups, a)) {
                return refuse("age-group");
            }
            self.reasons.push("age-group");
        }
        let subjects = job.subjects.iter().map(String::as_str);
        let hard: Vec<&str> = subjects.filter(|s| HARD_SUBJECTS.contains(s)).collect();
        if hard.is_empty() {
            let specialist = |s: &String| SPECIALIST_ONLY.contains(&s.as_str());
            if !t.subjects.is_empty() && t.subjects.iter().all(specialist) {
                return refuse("subject:general");
            }
            let mut subjects = job.subjects.iter();
            if subjects.any(|s| s != "general-english" && has(&t.subjects, s)) {
                self.reasons.push("subject");
            }
            return Ok(());
        }
        let mut held = hard.iter().filter(|s| has(&t.subjects, s));
        let Some(first) = held.next() else {
            return Err(format!("subject:{}", hard.join("+")));
        };
        // Who fits only as a teacher of other languages must teach this one, unless either side names none.
        if *first == OTHER_LANGUAGE && held.next().is_none() && !job.languages.is_empty() {
            let theirs = t.teach_languages.iter().flat_map(|raw| language_names(raw));
            let theirs: Vec<String> = theirs.collect();
            if !theirs.is_empty() && !job.languages.iter().any(|l| theirs.contains(l)) {
                return refuse("language");
            }
        }
        self.reasons.push("subject");
        Ok(())
    }

    /// Whether both sides state a pay in the same unit. The rate for cover lessons is no floor for any other work by the hour.
    fn pay(&mut self, t: &MatchTeacher, job: &MatchJob, cover: bool) -> Result<bool, String> {
        let Some(pay) = &job.pay else {
            return Ok(false);
        };
        // 0 and NaN are no figure.
        let stated = |floor: &f64| *floor != 0.0 && !floor.is_nan();
        // In TypeScript's order: 0.9 × 26 × 1,000,000 is a little more than 23,400,000.
        let (floor, gate) = match (pay.unit, cover) {
            (PayUnit::Month, false) => {
                let salary = t.expected_salary_m.filter(stated);
                let floor = salary.map(|millions| 0.9 * millions * 1_000_000.0);
                (floor, "pay-below-expectation")
            }
            (PayUnit::Hour, true) => {
                let rate = t.cover_rate_vnd.map(f64::from).filter(stated);
                (rate.map(|rate| 0.9 * rate), "pay-below-rate")
            }
            _ => return Ok(false),
        };
        let Some(floor) = floor else {
            return Ok(false);
        };
        if (pay.max as f64) < floor {
            return refuse(gate);
        }
        self.reasons.push("pay");
        Ok(true)
    }

    fn score(&self, pay_known: bool, age_ms: i64) -> i32 {
        let points = |reason: &&str| match *reason {
            "district" => 10,
            "subject" | "age-group" | "pay" => 8,
            "free-then" => 6,
            _ => 0,
        };
        let mut score = 60 + self.reasons.iter().map(points).sum::<i32>();
        if !pay_known {
            score -= 6;
        }
        if age_ms < 24 * HOUR_MS {
            score += 4;
        }
        for note in &self.notes {
            if note.ends_with("-preferred") {
                score -= 4;
            }
        }
        score.clamp(1, 100)
    }
}

fn lives_in_vietnam(t: &MatchTeacher) -> bool {
    matches!(t.lives_in.as_deref(), Some("city" | "elsewhere"))
}

fn kind_of_work(t: &MatchTeacher, job: &MatchJob) -> Gate {
    let takes = |kind| has(&t.job_types, kind);
    let place_only = |e: &&Employment| !matches!(e, Employment::Cover | Employment::Online);
    let wanted: Vec<&Employment> = job.employment.iter().filter(place_only).collect();
    if wanted.is_empty() {
        let any = ["fulltime", "parttime", "private"].into_iter().any(takes);
        return if any {
            Ok(())
        } else {
            refuse("not-job-seeking")
        };
    }
    let suits = |e: &&Employment| match e {
        Employment::FullTime => takes("fulltime"),
        Employment::PartTime => takes("parttime") || takes("private"),
        Employment::Private => takes("private"),
        Employment::Cover | Employment::Online => false,
    };
    if wanted.iter().any(suits) {
        return Ok(());
    }
    let wanted: Vec<String> = wanted.into_iter().map(word).collect();
    Err(format!("job-type:{}", wanted.join("+")))
}

/// Today's date in Vietnam, `YYYY-MM-DD`.
#[must_use]
pub fn vn_today(now: DbTime) -> String {
    vn_date(now)
}

#[cfg(test)]
#[path = "job_dms_gates_tests.rs"]
mod tests;
