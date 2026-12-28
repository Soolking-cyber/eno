//! `src/lib/teachers/export.ts` and `src/lib/kyc/export.ts`; unit `area:account#1`, note `area-account-1.md`.
//!
//! A teacher's part of the copy of their data a person may ask for, and the identity checks in it.
//!
//! ⛔ What is a storage path, a document or another person's account never leaves: the private video is a yes or no, the CV its file name,
//! a school that saw the Zalo number its name, and of an identity check only the columns named in [`identity_verification_export_of`].
//!
//! The caller, `/api/account/export`, stays in TypeScript (decision 58). ⛔ TypeScript gives every column of `TeacherProfile` by itself; a
//! new one must be added to [`TeacherColumns`] by hand, and `every_column_of_the_table_is_given` fails until it is.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use eno_db::{Db, DbError, DbTime, float15};
use eno_trust::{
    compliance_declaration_text::declaration,
    teachers_identity_mark::{MarkInput, mark_hidden},
};
use js_compat::json as js_json;
use serde::{Serialize, Serializer};
use serde_json::Value;
use uuid::Uuid;

/// Stored JSON, read as JavaScript reads it.
#[derive(Clone, Serialize)]
#[serde(transparent)]
struct Stored(Value);

impl TryFrom<String> for Stored {
    type Error = serde_json::Error;
    fn try_from(text: String) -> serde_json::Result<Self> {
        js_json::parse(&text).map(|value| Self(js_json::as_javascript(value)))
    }
}

/// `row` without `private`: the whole row, in the order of `schema.prisma`.
#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
struct TeacherColumns {
    id: String,
    profile_id: Uuid,
    listing_id: Option<String>,
    status: String,
    full_name: String,
    headline: String,
    bio: String,
    photo_url: Option<String>,
    video_url: Option<String>,
    video_on_request: bool,
    video_version: i32,
    nationality: String,
    native_speaker: bool,
    languages: Vec<String>,
    current_city: String,
    current_district: Option<String>,
    preferred_cities: Vec<String>,
    open_to_online: bool,
    available_from: Option<DbTime>,
    job_types: Vec<String>,
    age_groups: Vec<String>,
    subjects: Vec<String>,
    years_experience: i32,
    lives_in: Option<String>,
    current_province: Option<String>,
    current_district_key: Option<String>,
    teach_areas: Vec<String>,
    teach_areas_confirmed_at: Option<DbTime>,
    teach_languages: Vec<String>,
    english_level: Option<String>,
    experience_band: Option<String>,
    situation_version: Option<i32>,
    #[sqlx(try_from = "String")]
    experience: Stored,
    degree_level: Option<String>,
    degree_major: Option<String>,
    degree_institution: Option<String>,
    degree_year: Option<i32>,
    #[sqlx(try_from = "String")]
    certificates: Stored,
    #[serde(serialize_with = "as_prisma_reads_it")]
    expected_salary_m: Option<f64>,
    consent_public_at: DbTime,
    staff_contact_opt_in: bool,
    match_email_opt_in: bool,
    consent_at: DbTime,
    last_matched_at: Option<DbTime>,
    consent_public_version: Option<String>,
    match_email_opt_in_at: Option<DbTime>,
    match_email_notice_version: Option<String>,
    match_email_withdrawn_at: Option<DbTime>,
    staff_contact_opt_in_at: Option<DbTime>,
    staff_contact_notice_version: Option<String>,
    staff_contact_withdrawn_at: Option<DbTime>,
    cover_open: bool,
    cover_slots: Vec<String>,
    cover_areas: Vec<String>,
    cover_rate_vnd: Option<i32>,
    cover_confirmed_at: Option<DbTime>,
    cover_consent_at: Option<DbTime>,
    cover_consent_version: Option<String>,
    cover_withdrawn_at: Option<DbTime>,
    identity_mark_on: bool,
    identity_mark_at: Option<DbTime>,
    identity_mark_notice_version: Option<String>,
    identity_mark_withdrawn_at: Option<DbTime>,
    hide_from_search: bool,
    created_at: DbTime,
    updated_at: DbTime,
}

/// The lists allow NULL, which only a hand-made statement writes; Prisma reads one as empty.
const TEACHER_SQL: &str = r#"SELECT id, "profileId", "listingId", status, "fullName", headline, bio, "photoUrl",
    "videoUrl", "videoOnRequest", "videoVersion",
    nationality, "nativeSpeaker", coalesce(languages, '{}') AS languages, "currentCity", "currentDistrict",
    coalesce("preferredCities", '{}') AS "preferredCities", "openToOnline", "availableFrom", coalesce("jobTypes", '{}') AS "jobTypes",
    coalesce("ageGroups", '{}') AS "ageGroups", coalesce(subjects, '{}') AS subjects, "yearsExperience", "livesIn", "currentProvince",
    "currentDistrictKey", coalesce("teachAreas", '{}') AS "teachAreas", "teachAreasConfirmedAt",
    coalesce("teachLanguages", '{}') AS "teachLanguages", "englishLevel", "experienceBand", "situationVersion",
    experience::text AS experience, "degreeLevel", "degreeMajor", "degreeInstitution", "degreeYear", certificates::text AS certificates,
    "expectedSalaryM", "consentPublicAt", "staffContactOptIn", "matchEmailOptIn", "consentAt", "lastMatchedAt", "consentPublicVersion",
    "matchEmailOptInAt", "matchEmailNoticeVersion", "matchEmailWithdrawnAt", "staffContactOptInAt", "staffContactNoticeVersion",
    "staffContactWithdrawnAt", "coverOpen", coalesce("coverSlots", '{}') AS "coverSlots", coalesce("coverAreas", '{}') AS "coverAreas",
    "coverRateVnd", "coverConfirmedAt", "coverConsentAt", "coverConsentVersion", "coverWithdrawnAt", "identityMarkOn", "identityMarkAt",
    "identityMarkNoticeVersion", "identityMarkWithdrawnAt", "hideFromSearch", "createdAt", "updatedAt"
  FROM "TeacherProfile" WHERE "profileId" = $1"#;

fn as_prisma_reads_it<S: Serializer>(
    value: &Option<f64>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    value.map(float15).serialize(serializer)
}

/// The columns about "Identity verified", by what they record now: the teacher's own hiding and showing, never a consent.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct IdentityMark {
    hidden: bool,
    shown_again_at: Option<DbTime>,
    hidden_at: Option<DbTime>,
    words_version: Option<String>,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct PrivateRow {
    phone: Option<String>,
    email: Option<String>,
    cv_file_name: Option<String>,
    video_path: Option<String>,
    updated_at: DbTime,
    cover_zalo: Option<String>,
    cover_zalo_at: Option<DbTime>,
    cover_zalo_version: Option<String>,
    cover_zalo_withdrawn_at: Option<DbTime>,
    cover_zalo_invited_at: Option<DbTime>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Private {
    phone: Option<String>,
    email: Option<String>,
    cv_file_name: Option<String>,
    updated_at: DbTime,
    has_private_video: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CoverZalo {
    number: Option<String>,
    granted_at: Option<DbTime>,
    notice_version: Option<String>,
    withdrawn_at: Option<DbTime>,
    invited_at: Option<DbTime>,
    seen_by: Vec<SeenBy>,
}

/// A school that saw the number, by its name of that day.
#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
struct SeenBy {
    viewer_name: String,
    grant_at: DbTime,
    revealed_at: DbTime,
}

/// Where the private video was asked for and sent.
#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
struct VideoShare {
    conversation_id: String,
    requested_at: Option<DbTime>,
    shared_at: Option<DbTime>,
    revoked_at: Option<DbTime>,
}

/// What the AI judge made of the teacher for one job, and what was done with it: data about the teacher, so theirs.
#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
struct JobMatch {
    listing_id: String,
    score: i32,
    #[sqlx(try_from = "String")]
    reasons: Stored,
    #[sqlx(try_from = "String")]
    concerns: Stored,
    decision: String,
    #[sqlx(try_from = "String")]
    model_versions: Stored,
    staff_status: Option<String>,
    created_at: DbTime,
    emailed_at: Option<DbTime>,
    job_title: String,
}

/// Written with `js_compat::json::stringify`, it is the answer of `teacherExportOf`.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeacherExport {
    #[serde(flatten)]
    row: TeacherColumns,
    identity_mark: IdentityMark,
    private: Option<Private>,
    cover_zalo: Option<CoverZalo>,
    video_shares: Vec<VideoShare>,
    matches: Vec<JobMatch>,
}

/// It is all about one person: nothing of it may reach a log.
impl fmt::Debug for TeacherExport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TeacherExport").finish_non_exhaustive()
    }
}

/// `teacherExportOf`: what a teacher entered and what eno recorded about it. `None` without a teacher profile.
///
/// # Errors
/// The database's, from any of the reads: half a copy must not look like a whole one.
pub async fn teacher_export_of(db: &Db, profile: Uuid) -> Result<Option<TeacherExport>, DbError> {
    let row: Option<TeacherColumns> = sqlx::query_as(TEACHER_SQL)
        .bind(profile)
        .fetch_optional(db)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let private: Option<PrivateRow> = sqlx::query_as(
        r#"SELECT phone, email, "cvFileName", "videoPath", "updatedAt", "coverZalo", "coverZaloAt", "coverZaloVersion",
             "coverZaloWithdrawnAt", "coverZaloInvitedAt"
           FROM "TeacherPrivate" WHERE "teacherProfileId" = $1"#,
    )
    .bind(&row.id)
    .fetch_optional(db)
    .await?;
    let video_shares = sqlx::query_as(
        r#"SELECT s."conversationId", s."requestedAt", s."sharedAt", s."revokedAt"
           FROM "TeacherVideoShare" s JOIN "Conversation" c ON c.id = s."conversationId"
           WHERE c."sellerProfileId" = $1 ORDER BY s."conversationId""#,
    )
    .bind(profile)
    .fetch_all(db)
    .await?;
    let matches = sqlx::query_as(
        r#"SELECT m."listingId", m.score, m.reasons::text AS reasons, m.concerns::text AS concerns, m.decision,
             m."modelVersions"::text AS "modelVersions", m."staffStatus", m."createdAt", m."emailedAt", l.title AS "jobTitle"
           FROM "TeacherJobMatch" m JOIN "Listing" l ON l.id = m."listingId"
           WHERE m."teacherProfileId" = $1 ORDER BY m."createdAt" DESC, m.id"#,
    )
    .bind(&row.id)
    .fetch_all(db)
    .await?;
    let seen_by = sqlx::query_as(
        r#"SELECT "viewerName", "grantAt", "revealedAt" FROM "TeacherZaloReveal"
           WHERE "teacherProfileId" = $1 ORDER BY "revealedAt" DESC, id"#,
    )
    .bind(&row.id)
    .fetch_all(db)
    .await?;
    let hidden = mark_hidden(&MarkInput {
        profile_id: row.profile_id,
        full_name: None,
        identity_mark_on: row.identity_mark_on,
        identity_mark_withdrawn_at: row.identity_mark_withdrawn_at,
    });
    let identity_mark = IdentityMark {
        hidden,
        shown_again_at: row.identity_mark_at,
        hidden_at: row.identity_mark_withdrawn_at,
        words_version: row.identity_mark_notice_version.clone(),
    };
    let (private, cover_zalo) = private.map(|p| p.shown(seen_by)).unzip();
    Ok(Some(TeacherExport {
        row,
        identity_mark,
        private,
        cover_zalo,
        video_shares,
        matches,
    }))
}

impl PrivateRow {
    fn shown(self, seen_by: Vec<SeenBy>) -> (Private, CoverZalo) {
        let private = Private {
            phone: self.phone,
            email: self.email,
            cv_file_name: self.cv_file_name,
            updated_at: self.updated_at,
            has_private_video: self.video_path.is_some_and(|path| !path.is_empty()),
        };
        let cover_zalo = CoverZalo {
            number: self.cover_zalo,
            granted_at: self.cover_zalo_at,
            notice_version: self.cover_zalo_version,
            withdrawn_at: self.cover_zalo_withdrawn_at,
            invited_at: self.cover_zalo_invited_at,
            seen_by,
        };
        (private, cover_zalo)
    }
}

/// `IDENTITY_EXPORT_SELECT`: all that is read of a check. ⛔ Never a name, a date of birth, a document number, the evidence or a hash of the
/// person.
#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct IdentityExportRow {
    pub tier: String,
    pub method: String,
    pub status: String,
    pub submitted_at: DbTime,
    pub decided_at: Option<DbTime>,
    pub declaration_version: Option<String>,
    pub declaration_hash: Option<String>,
    pub declared_at: Option<DbTime>,
    pub declaration_ip: Option<String>,
}

/// It holds a person's address.
impl fmt::Debug for IdentityExportRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdentityExportRow").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Words {
    pub vi: &'static str,
    pub en: &'static str,
}

/// What the person affirmed before the upload.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclarationExport {
    pub version: String,
    pub declared_at: Option<DbTime>,
    pub ip: Option<String>,
    pub hash: Option<String>,
    /// Of this version. `None` for one this build does not know: no words it cannot vouch for.
    pub words: Option<Words>,
}

/// It holds a person's address.
impl fmt::Debug for DeclarationExport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeclarationExport")
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityVerificationExport {
    pub tier: String,
    pub method: String,
    pub status: String,
    pub submitted_at: DbTime,
    pub decided_at: Option<DbTime>,
    /// `None` for a check from before there was a declaration.
    pub declaration: Option<DeclarationExport>,
}

#[must_use]
pub fn identity_verification_export_rows(
    rows: Vec<IdentityExportRow>,
) -> Vec<IdentityVerificationExport> {
    let export = |row: IdentityExportRow| {
        let version = row.declaration_version.filter(|id| !id.is_empty());
        IdentityVerificationExport {
            tier: row.tier,
            method: row.method,
            status: row.status,
            submitted_at: row.submitted_at,
            decided_at: row.decided_at,
            declaration: version.map(|version| DeclarationExport {
                words: declaration(&version).map(|known| Words {
                    vi: &known.vi,
                    en: &known.en,
                }),
                version,
                declared_at: row.declared_at,
                ip: row.declaration_ip,
                hash: row.declaration_hash,
            }),
        }
    };
    rows.into_iter().map(export).collect()
}

/// Every identity check of the account, the oldest first.
///
/// # Errors
/// The database's.
pub async fn identity_verification_export_of(
    db: &Db,
    profile: Uuid,
) -> Result<Vec<IdentityVerificationExport>, DbError> {
    let rows = sqlx::query_as(
        r#"SELECT tier, method, status, "submittedAt", "decidedAt", "declarationVersion", "declarationHash", "declaredAt", "declarationIp"
           FROM identity_verifications WHERE "profileId" = $1 ORDER BY "submittedAt", id"#,
    )
    .bind(profile)
    .fetch_all(db)
    .await?;
    Ok(identity_verification_export_rows(rows))
}

#[cfg(test)]
#[path = "export_tests.rs"]
mod tests;
