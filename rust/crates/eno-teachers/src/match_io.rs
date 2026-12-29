//! `src/lib/teachers/match-io.ts`; unit `shared:lib/teachers#4`, note `shared-lib_teachers-4.md`.
//!
//! The part of the contract with the local teacher matcher that the site itself uses. ⛔ The export, the import and their checks stay in
//! TypeScript with their only caller, `scripts/teachers-match.ts`: a program on the owner's Mac reads its exact output.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::teachers_places::CITY_PROVINCE;
use uuid::Uuid;

use crate::profile::AI_NOTICE_VERSION;

/// The version of the judge's prompt. Only verdicts under it are mailed.
pub const JUDGE_PROMPT_VERSION: &str = "teachers-judge-v2";

/// A pair the judge scored at or above this, and called a match, is a match. The privacy page names it.
pub const MATCH_MIN_SCORE: i32 = 70;

/// `TEACHING_JOB_WHERE`, the one definition of a live teaching job, for a `"Listing" l` joined with its `"Category" c`.
///
/// ⛔ Never the whole filter: without `not_a_review_seats_listing_filter` beside it, teachers are offered a store reviewer's test job.
pub const TEACHING_JOB_SQL: &str = r#"l.status = 'active' AND l.verified AND l."listingType" = 'job' AND l."subcategorySlug" = 'teaching' AND c.slug = 'jobs'"#;

/// "Email me jobs that match my profile" counts only under the AI notice in force.
#[must_use]
pub fn email_consented(opt_in: bool, notice: Option<&str>) -> bool {
    opt_in && notice == Some(AI_NOTICE_VERSION)
}

/// The city a teacher can work in, from the province in `Listing.city`; the exact text only.
#[must_use]
pub fn province_to_city_slug(province: Option<&str>) -> Option<&'static str> {
    match province? {
        // Several cities lie in these two: the best known one stands for the province.
        "Hồ Chí Minh" => Some("ho-chi-minh-city"),
        "An Giang" => Some("phu-quoc"),
        province => CITY_PROVINCE
            .iter()
            .find_map(|(city, name)| (*name == province).then_some(*city)),
    }
}

/// `EMAIL_TEACHER_SELECT`: a name for the greeting, the account for the unsubscribe link, the two addresses.
#[derive(Clone, Debug)]
pub struct EmailTeacherRow {
    pub id: String,
    pub full_name: String,
    pub profile_id: Uuid,
    pub private_email: Option<String>,
    pub profile_email: Option<String>,
}

#[cfg(test)]
#[path = "match_io_tests.rs"]
mod tests;
