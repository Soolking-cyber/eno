//! `src/lib/teachers/job-dms/extract.ts`; unit `shared:lib/teachers/job-dms#2`, note `shared-lib_teachers_job-dms-2.md`.
//!
//! What the rules read in a job post: pure and deterministic. A field is stated or absent; a requirement that the post does not state is
//! never invented. All of it reads the folded text, in UTF-16 units as the TypeScript does.
//!
//! ⛔ Never read here: a gender, an age, a race or a nationality as a fact about the job. A post that asks for one is refused whole
//! (`deny`), and "native speaker" is a level of English.

#![warn(unused, clippy::all, clippy::todo)]

mod deny;
mod kind;
mod languages;
mod pattern;
mod patterns;
mod pay;
mod places;
mod requirements;
mod schedule;
#[cfg(test)]
mod tests;

use eno_base::fold::fold;
use js_compat::text::nfkc;
use serde::{Deserialize, Serialize};

use crate::match_emails::is_visa_worded;
use pattern::{Units, units};
use patterns as p;

pub use languages::{language_names, title_names_other_subject};

/// Stored facts carry it, and a run reads the posts under an older one again. The same word as in the TypeScript.
pub const RULES_VERSION: &str = "job-rules-2026-12-22a";

/// Only a pay gate of ±10 % reads it; it is shown to nobody.
pub const USD_VND: i64 = 26_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Poster {
    School,
    Agency,
    Teacher,
    Parent,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mention {
    Nation,
    Country,
    Passport,
    Gender,
    Age,
    Looks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    JobOffer,
    CoverRequest,
    JobSeeker,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Employment {
    FullTime,
    PartTime,
    Cover,
    Private,
    Online,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DenyReason {
    Discriminatory,
    AdultVenue,
    Fee,
    Gender,
    Nationality,
    VisaOnly,
    NotVietnam,
    VietnameseOriented,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Need {
    Required,
    Preferred,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PayUnit {
    Hour,
    Session,
    Day,
    Month,
    /// [`read_post`] gives no pay instead.
    Unknown,
}

/// A part of the day: from 6, from 12, and 17 to 21.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Am,
    Pm,
    Eve,
}

/// Whole VND per unit; a figure in USD is converted at [`USD_VND`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pay {
    pub min: i64,
    pub max: i64,
    pub unit: PayUnit,
    /// The words as read, a record only: a message builds its own.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    /// `YYYY-MM-DD` in Vietnam.
    pub date: Option<String>,
    /// `mon` to `sun`.
    pub day: Option<String>,
    pub part: Option<Part>,
    /// The hour in which the lesson starts, when a clock time is stated.
    pub hour: Option<u8>,
    /// Built from what was read, never copied from the post.
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Requirements {
    pub native: Need,
    pub degree: Need,
    pub tefl: Need,
    pub min_years: Option<u8>,
    /// An English certificate at C1 or C2. Facts stored before 2026-10-22 have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proficiency: Option<Need>,
    /// The teacher must already be in Vietnam.
    pub in_vietnam: bool,
    pub abroad_ok: bool,
}

/// Stored as `ExternalJobPost.facts.rules`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleFacts {
    pub version: String,
    pub kind: JobKind,
    pub employment: Vec<Employment>,
    pub poster: Poster,
    /// Teach-area keys: hubs, districts, `p-<code>`, `online`.
    pub places: Vec<String>,
    /// Ho Chi Minh City without a district.
    pub city_only: bool,
    pub pay: Option<Pay>,
    pub schedule: Option<Schedule>,
    /// `kids`, `teens`, `adults`.
    pub age_groups: Vec<String>,
    pub subjects: Vec<String>,
    /// The other languages it teaches. Old stored facts may have none.
    #[serde(default)]
    pub languages: Vec<String>,
    pub requirements: Requirements,
    /// Set when the post must never be matched.
    pub deny: Option<DenyReason>,
    /// A person-directed word that the refusals could not place: the post is held.
    pub mention: Option<Mention>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ReadOpts<'a> {
    /// The text is a job by construction, so it needs no hiring words.
    pub listing: bool,
    /// The job's own title, which says what the role is.
    pub title: Option<&'a str>,
    /// The text is only the job's fields, without a body.
    pub fields_only: bool,
}

/// `foldPost`: the folded text that every rule reads, with a space on either end. ⚠️ It has no line breaks left.
pub fn fold_post(text: &str) -> String {
    let folded = fold(&nfkc(text));
    let plain = folded.replace(['‘', '’'], "'").replace(['–', '—'], "-");
    format!(" {plain} ")
}

/// `readSubjects`: the keys of the teacher taxonomy that a post names outright.
fn read_subjects(t: &Units) -> Vec<String> {
    let named: [(&pattern::Pattern, &str); 7] = [
        (&p::IELTS, "ielts"),
        (&p::TOEIC_TOEFL, "toefl-toeic"),
        (&p::CAMBRIDGE, "cambridge"),
        (&p::PHONICS, "phonics"),
        (&p::BUSINESS_ENGLISH, "business-english"),
        (&p::STEM, "stem"),
        (&p::GENERAL_ENGLISH, "general-english"),
    ];
    let named = named.into_iter().filter(|(pattern, _)| pattern.test(t));
    named.map(|(_, subject)| subject.to_owned()).collect()
}

/// `readPost`: every fact that a rule can state. The time of the post anchors "tomorrow".
///
/// ⛔ Call it in `spawn_blocking`: the regexes go back over the text, and a listing's has up to 5,000 characters.
pub fn read_post(text: &str, posted_at_ms: i64, o: ReadOpts<'_>) -> RuleFacts {
    let t = &units(&fold_post(text));
    let clauses = &requirements::Clauses::of(t);
    let pay = pay::read_pay(t, clauses);
    let title = o.title.filter(|title| !title.is_empty());
    let title_is = |rule: fn(&str) -> bool| title.is_some_and(rule);
    let kind = if title_is(title_names_other_subject) {
        JobKind::Other
    } else {
        kind::read_kind(t, o.listing)
    };
    let (places, city_only) = places::read_places(t);
    let deny = deny::deny_reason(text).or_else(|| {
        if title_is(languages::title_asks_nationality) {
            Some(DenyReason::Nationality)
        } else if kind == JobKind::Other && is_visa_worded(text) {
            // Only about visas or work permits, without a teaching job. A job that mentions them too stays.
            Some(DenyReason::VisaOnly)
        } else if title_is(languages::title_takes_vietnamese_only)
            || languages::vietnamese_without_foreigner_cue(text)
            || (o.fields_only && title_is(languages::title_is_vietnamese_only))
        {
            Some(DenyReason::VietnameseOriented)
        } else {
            None
        }
    });
    let mut taught = languages::read_languages(t);
    for name in title.map(languages::title_languages).unwrap_or_default() {
        languages::add(&mut taught, &name);
    }
    let mut subjects = read_subjects(t);
    if !taught.is_empty() {
        subjects.push("other-language".to_owned());
    }
    RuleFacts {
        version: RULES_VERSION.to_owned(),
        kind,
        employment: kind::read_employment(t, clauses, pay.as_ref(), kind),
        poster: kind::read_poster(t),
        places,
        city_only,
        pay,
        schedule: (kind == JobKind::CoverRequest)
            .then(|| schedule::read_schedule(t, posted_at_ms))
            .flatten(),
        age_groups: requirements::read_age_groups(t),
        subjects,
        languages: taught,
        requirements: requirements::read_requirements(t, clauses),
        deny,
        mention: match deny {
            Some(_) => None,
            None => deny::demographic_mention(t),
        },
    }
}
