//! `src/lib/teachers/page-row.ts`; unit `area:listings#4`, note `area-listings-4.md`.
//!
//! The one row behind a teacher listing. Of `TeacherPrivate` only the video's path is read, and no phone, mail or Zalo. No status
//! filter (the route checks the listing) and no cache (React's `cache()` covers one web render only).

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_db::sqlx;
use serde_json::Value;
use uuid::Uuid;

/// Nothing of this goes out as it is: `app_profile` picks what the page prints.
#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct TeacherPageRow {
    pub full_name: String,
    pub headline: String,
    pub bio: String,
    pub photo_url: Option<String>,
    pub video_url: Option<String>,
    pub nationality: String,
    pub languages: Option<Vec<String>>,
    pub available_from: Option<DbTime>,
    pub job_types: Option<Vec<String>>,
    pub age_groups: Option<Vec<String>>,
    pub subjects: Option<Vec<String>>,
    #[sqlx(try_from = "String")]
    pub experience: StoredJson,
    pub degree_level: Option<String>,
    pub degree_major: Option<String>,
    pub degree_institution: Option<String>,
    pub degree_year: Option<i32>,
    #[sqlx(try_from = "String")]
    pub certificates: StoredJson,
    #[sqlx(rename = "expectedSalaryM")]
    pub expected_salary_m: Option<f64>,
    pub updated_at: DbTime,
    pub lives_in: Option<String>,
    pub current_city: String,
    pub current_district_key: Option<String>,
    pub current_province: Option<String>,
    pub teach_areas: Option<Vec<String>>,
    pub teach_languages: Option<Vec<String>>,
    pub english_level: Option<String>,
    pub experience_band: Option<String>,
    pub cover_open: bool,
    pub cover_slots: Option<Vec<String>>,
    pub cover_rate_vnd: Option<i32>,
    pub cover_confirmed_at: Option<DbTime>,
    pub cover_consent_version: Option<String>,
    pub video_on_request: bool,
    pub hide_from_search: bool,
    pub profile_id: Uuid,
    pub identity_mark_on: bool,
    pub identity_mark_withdrawn_at: Option<DbTime>,
    /// `private.videoPath`.
    pub private_video_path: Option<String>,
    /// `listing.identityMarkNotice`: the card's cache of the mark.
    pub identity_mark_notice: Option<String>,
}

/// A `jsonb` value, read as JavaScript reads it.
#[derive(Clone, PartialEq)]
pub struct StoredJson(pub Value);

impl TryFrom<String> for StoredJson {
    type Error = serde_json::Error;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        js_compat::json::parse(&text).map(Self)
    }
}

pub async fn get_teacher_page_row(
    db: &Db,
    listing_id: &str,
) -> Result<Option<TeacherPageRow>, DbError> {
    let row = sqlx::query_as(
        r#"SELECT t."fullName", t."headline", t."bio", t."photoUrl", t."videoUrl", t."nationality", t."languages",
            t."availableFrom", t."jobTypes", t."ageGroups", t."subjects", t."experience"::text AS "experience",
            t."degreeLevel", t."degreeMajor", t."degreeInstitution", t."degreeYear", t."certificates"::text AS "certificates",
            t."expectedSalaryM", t."updatedAt", t."livesIn", t."currentCity", t."currentDistrictKey", t."currentProvince",
            t."teachAreas", t."teachLanguages", t."englishLevel", t."experienceBand", t."coverOpen", t."coverSlots",
            t."coverRateVnd", t."coverConfirmedAt", t."coverConsentVersion", t."videoOnRequest", t."hideFromSearch",
            t."profileId", t."identityMarkOn", t."identityMarkWithdrawnAt",
            p."videoPath" AS "privateVideoPath", l."identityMarkNotice"
        FROM "TeacherProfile" t
        LEFT JOIN "TeacherPrivate" p ON p."teacherProfileId" = t."id"
        LEFT JOIN "Listing" l ON l."id" = t."listingId"
        WHERE t."listingId" = $1"#,
    )
    .bind(listing_id)
    .fetch_optional(db)
    .await?;
    Ok(row)
}
