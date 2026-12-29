//! `src/lib/teachers/publish.ts`; unit `shared:lib/teachers#9`, note `shared-lib_teachers-9.md`.
//!
//! THE ONLY WRITER OF TEACHER LISTINGS. Not the generic listing core: a person's profile is not sent to Facebook, Meta, the
//! shared search or partner webhooks. ⛔ The teacher's phone never goes on the Seller row: it lives only in `TeacherPrivate`.
//!
//! ⚠️ A route runs a save inside `Db::run_to_end`: a visitor who leaves must not stop the copies and the work after the commit.
#![warn(unused, clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use eno_ai::claude_first::GoogleGenAI;
use eno_base::listing_image::{is_listing_image_url, listing_object_key};
use eno_base::log::{ErrorInfo, log_error};
use eno_base::publish_guard::{PublishBlockCode, PublishBlocked};
use eno_base::ranking_formula::{BrowseInput, browse_rank_score};
use eno_base::review_seat_accounts::is_review_seat_email;
use eno_base::teachers_constants::{
    IDENTITY_MARK_NOTICE_VERSION, TEACHER_LISTING_TYPE, TEACHERS_CATEGORY_SLUG, is_cv_upload_token,
};
use eno_base::teachers_cover::{COVER_CONSENT_VERSION, cover_stamp};
use eno_base::teachers_photo_focus::photo_focus_attributes;
use eno_base::teachers_places::{PlaceSituation, cover_reach_of};
use eno_bridge::Purge;
use eno_core::cx::Cx;
use eno_core::supabase_admin::{LISTING_VIDEOS_BUCKET, TEACHER_CVS_BUCKET, TEACHER_VIDEOS_BUCKET};
use eno_core::teachers_revalidate::district_pages_of;
use eno_db::sqlx::{self, Row, postgres::PgRow};
use eno_db::{Db, DbError, DbTime, LockKey, Tx, cuid};
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use eno_trust::compliance_seller_publish_gate::{PublishError, assert_seller_may_publish};
use eno_trust::media::is_canonical_video_url;
use eno_trust::storage_purge::purge_storage_objects;
use eno_trust::storage_tombstones::{TombstoneReason, TombstoneRef};
use eno_trust::teachers_identity_mark::{
    MarkInput, MarkState, mark_hidden, mark_shown_for, mark_state,
};
use eno_trust::teachers_identity_mark_card::write_mark_card;
use eno_trust::trust::initial_seller_trust;
use js_compat::json::stringify;
use js_compat::text::{trim, utf16_truncate};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::cv_store::{cv_path_for, safe_cv_file_name};
use crate::photo_check::Pixels;
use crate::photo_verdict::{
    PhotoBudget, PhotoResult, record_photo_refusal, teacher_photo_key, teacher_photo_verdict,
};
use crate::profile::{
    AI_NOTICE_VERSION, COVER_FIELDS, Errors, PUBLISH_NOTICE_VERSION, PhoneWaiverBase, Step,
    TEACHER_SITUATION_VERSION, TEACHER_STEPS, TeacherInput, cover_is_public, has_teaching_goal,
    is_legacy_teacher_body, normalize_cover_fields, normalize_for_save, normalize_teacher_input,
    phone_waived, split_goal_errors, teacher_card_price, teacher_card_price_from_saved,
    teacher_facet_tokens, teacher_free_text_fields, validate_teacher_input, where_skipped,
};
use crate::projection::{
    CategoryNames, teacher_input_of_row, teacher_listing_projection, teacher_mirrors,
    teacher_search_text, without_cover_facets,
};
use crate::text_screen::teacher_text_refusal;
use crate::video::{
    StoredVideo, VideoBody, VideoHome, VideoPlan, VideoRef, VideoRefusal, plan_video_change,
};
use crate::video_store::{
    copy_private_video_to_public, copy_public_video_to_private, owns_public_video,
    private_video_path_for, public_video_key_for, remove_unreferenced_private_videos,
};
use crate::zalo::{WithdrawZalo, withdraw_zalo_for_cover_off};

// What the tests record instead of running, as the TypeScript recording mocks it: the tombstone writes, the page purges and
// the delete of a listing.
mod deps {
    #[cfg(test)]
    pub(super) use super::tests::neighbours::*;
    #[cfg(not(test))]
    pub(super) use real::*;

    #[cfg(not(test))]
    mod real {
        pub(in super::super) use eno_core::teachers_revalidate::revalidate_teacher_pages;
        pub(in super::super) use eno_listings::listings::delete_listing_core;
        pub(in super::super) use eno_trust::storage_tombstones::{
            clear_tombstones, write_tombstones,
        };
    }
}

/// Which notice the page showed an older version of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Notice {
    Publish,
    Cover,
    Ai,
}

/// Every way a save refuses or fails. The text of each is the message of the TypeScript error.
#[derive(Debug)]
pub enum SaveError {
    /// `forbidden`: a review seat never has a teacher profile.
    ReviewSeat,
    /// `invalid_teacher_profile`, with the fields in the order they were written.
    Validation(Errors),
    /// `profile_changed`.
    ProfileChanged,
    /// `notice_changed`.
    NoticeChanged(Notice),
    /// `cover_changed`.
    CoverConflict,
    /// `video_changed`.
    VideoConflict,
    /// `video_store_failed`.
    VideoStore,
    /// `photo_check_unavailable:<why>`.
    PhotoCheckUnavailable(&'static str),
    /// `no_teaching_goal`.
    NoGoal,
    /// `identity_mark_changed`.
    IdentityMarkConflict,
    Blocked(PublishBlocked),
    Db(DbError),
    /// For the log.
    Other(String),
}

impl From<DbError> for SaveError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for SaveError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

impl From<eno_core::cx::Error> for SaveError {
    fn from(error: eno_core::cx::Error) -> Self {
        match error {
            eno_core::cx::Error::Db(e) => Self::Db(e),
            other => Self::Other(other.to_string()),
        }
    }
}

impl From<PublishError> for SaveError {
    fn from(error: PublishError) -> Self {
        match error {
            PublishError::Blocked(b) => Self::Blocked(b),
            PublishError::Db(e) => Self::Db(e),
        }
    }
}

fn no_random() -> SaveError {
    SaveError::Other("no random bytes".to_owned())
}

fn blocked(code: PublishBlockCode, detail: Option<String>) -> SaveError {
    SaveError::Blocked(PublishBlocked { code, detail })
}

fn invalid(key: &str, code: &'static str) -> SaveError {
    SaveError::Validation(Errors(vec![(key.to_owned(), code)]))
}

fn report(message: String, op: &str) {
    let error = ErrorInfo {
        name: None,
        message,
        stack: None,
    };
    log_error(
        error,
        serde_json::Map::from_iter([("op".to_owned(), op.into())]),
    );
}

// ── Pure rules ───────────────────────────────────────────────────────────────────────────────────────────────────

/// How much of the cover a body carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverPart {
    None,
    All,
    Partial,
}

/// Every cover field or the save is refused: absence is never read as "off".
#[must_use]
pub fn cover_part_of(raw: &Value) -> CoverPart {
    let n = COVER_FIELDS
        .iter()
        .filter(|k| raw.get(**k).is_some())
        .count();
    match n {
        0 => CoverPart::None,
        n if n == COVER_FIELDS.len() => CoverPart::All,
        _ => CoverPart::Partial,
    }
}

/// A cover body from the form before the redesign still sends the picked areas.
#[must_use]
pub fn is_legacy_cover_body(raw: &Value) -> bool {
    raw.get("coverAreas").is_some()
}

fn notice_is(raw: &Value, field: &str, version: &str) -> bool {
    raw.get(field).and_then(Value::as_str) == Some(version)
}

fn cover_base_of(raw: &Value) -> Option<&str> {
    raw.get("coverBase").and_then(Value::as_str)
}

/// The join form's "Identity verified" switch, turned off before the first Publish. Create only.
fn hidden_at_publish(raw: &Value) -> bool {
    raw.get("identityMarkHidden") == Some(&Value::Bool(true))
}

/// The CV a first Publish carries: a token, never a path.
fn cv_upload_of(raw: &Value) -> Option<&str> {
    raw.get("cvUpload")
        .and_then(Value::as_str)
        .filter(|v| is_cv_upload_token(v))
}

/// A `cvUpload` that is there but is no token.
fn cv_upload_unnamed(raw: &Value) -> bool {
    raw.get("cvUpload").is_some_and(|v| !v.is_null()) && cv_upload_of(raw).is_none()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OptInDefaults {
    reported: bool,
    match_email: bool,
    staff_call: bool,
}

/// The client's word can only take a default away.
fn opt_in_defaults_of(raw: &Value) -> OptInDefaults {
    match raw.get("optInDefaults") {
        Some(v @ (Value::Object(_) | Value::Array(_))) => OptInDefaults {
            reported: true,
            match_email: v.get("matchEmail") != Some(&Value::Bool(false)),
            staff_call: v.get("staffCall") != Some(&Value::Bool(false)),
        },
        _ => OptInDefaults {
            reported: false,
            match_email: true,
            staff_call: true,
        },
    }
}

/// The stored cover columns.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoredCover {
    pub cover_open: bool,
    pub cover_slots: Vec<String>,
    pub cover_areas: Vec<String>,
    pub cover_rate_vnd: Option<i32>,
    pub cover_consent_at: Option<DbTime>,
    pub cover_consent_version: Option<String>,
    pub cover_confirmed_at: Option<DbTime>,
    pub cover_withdrawn_at: Option<DbTime>,
}

fn strings(row: &PgRow, name: &str) -> Result<Vec<String>, sqlx::Error> {
    Ok(row
        .try_get::<Option<Vec<String>>, _>(name)?
        .unwrap_or_default())
}

fn stored_cover(row: &PgRow) -> Result<StoredCover, sqlx::Error> {
    Ok(StoredCover {
        cover_open: row.try_get("coverOpen")?,
        cover_slots: strings(row, "coverSlots")?,
        cover_areas: strings(row, "coverAreas")?,
        cover_rate_vnd: row.try_get("coverRateVnd")?,
        cover_consent_at: row.try_get("coverConsentAt")?,
        cover_consent_version: row.try_get("coverConsentVersion")?,
        cover_confirmed_at: row.try_get("coverConfirmedAt")?,
        cover_withdrawn_at: row.try_get("coverWithdrawnAt")?,
    })
}

/// The stale-client rule of both saves.
fn assert_cover_base(base: Option<&str>, stored: Option<&StoredCover>) -> Result<(), SaveError> {
    let conflict = match base {
        None => stored.is_some_and(|s| s.cover_open),
        Some(base) => {
            let none = StoredCover::default();
            let s = stored.unwrap_or(&none);
            cover_stamp(
                s.cover_open,
                &s.cover_slots,
                &s.cover_areas,
                s.cover_rate_vnd,
            ) != base
        }
    };
    if conflict {
        return Err(SaveError::CoverConflict);
    }
    Ok(())
}

/// The server-written cover columns of a save.
#[derive(Clone, Debug, PartialEq)]
pub struct CoverColumns {
    pub cover_open: bool,
    pub cover_slots: Vec<String>,
    pub cover_areas: Vec<String>,
    pub cover_rate_vnd: Option<f64>,
    pub cover_confirmed_at: Option<DbTime>,
    pub cover_consent_at: Option<DbTime>,
    pub cover_consent_version: Option<String>,
    pub cover_withdrawn_at: Option<DbTime>,
}

/// Never read from the request: the areas are derived, the stamps move only on what the teacher did.
#[must_use]
pub fn cover_writes(
    t: &TeacherInput,
    stored: Option<&StoredCover>,
    now: DbTime,
    confirm: bool,
) -> CoverColumns {
    let on = cover_is_public(t);
    let was_on = stored.is_some_and(|s| s.cover_open);
    let situation = PlaceSituation {
        lives_in: t.lives_in,
        current_city: &t.current_city,
        current_province: &t.current_province,
        job_types: &t.job_types,
    };
    let reach: Vec<String> = cover_reach_of(&situation, &t.teach_areas)
        .into_iter()
        .map(str::to_owned)
        .collect();
    // ORDER-SENSITIVE and joined by commas, as `join()`.
    let changed = stored.is_none_or(|s| {
        s.cover_rate_vnd.map(f64::from) != t.cover_rate_vnd
            || s.cover_slots.join(",") != t.cover_slots.join(",")
            || s.cover_areas.join(",") != reach.join(",")
    });
    let confirmed = on && (confirm || !was_on || changed);
    let fresh = on
        && (!was_on
            || stored.and_then(|s| s.cover_consent_version.as_deref())
                != Some(COVER_CONSENT_VERSION));
    CoverColumns {
        cover_open: on,
        cover_slots: t.cover_slots.clone(),
        cover_areas: reach,
        cover_rate_vnd: t.cover_rate_vnd,
        cover_confirmed_at: if confirmed {
            Some(now)
        } else {
            stored.and_then(|s| s.cover_confirmed_at)
        },
        cover_consent_at: if fresh {
            Some(now)
        } else {
            stored.and_then(|s| s.cover_consent_at)
        },
        cover_consent_version: if fresh {
            Some(COVER_CONSENT_VERSION.to_owned())
        } else {
            stored.and_then(|s| s.cover_consent_version.clone())
        },
        cover_withdrawn_at: if was_on && !on {
            Some(now)
        } else {
            stored.and_then(|s| s.cover_withdrawn_at)
        },
    }
}

/// One opt-in's switch and its evidence.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OptIn {
    pub on: bool,
    pub at: Option<DbTime>,
    pub version: Option<String>,
    pub withdrawn_at: Option<DbTime>,
}

/// Each opt-in is its own switch with its own evidence; one kept on from an older notice is stamped again.
#[must_use]
pub fn opt_in_writes(on: bool, stored: Option<&OptIn>, now: DbTime) -> OptIn {
    let was_on = stored.is_some_and(|s| s.on);
    let fresh =
        on && (!was_on || stored.and_then(|s| s.version.as_deref()) != Some(AI_NOTICE_VERSION));
    OptIn {
        on,
        at: if fresh {
            Some(now)
        } else {
            stored.and_then(|s| s.at)
        },
        version: if fresh {
            Some(AI_NOTICE_VERSION.to_owned())
        } else {
            stored.and_then(|s| s.version.clone())
        },
        withdrawn_at: if was_on && !on {
            Some(now)
        } else {
            stored.and_then(|s| s.withdrawn_at)
        },
    }
}

/// Screens every text a teacher typed. The refusal names the field, never the word.
fn screen_teacher_texts(t: &TeacherInput) -> Result<(), SaveError> {
    for (field, text) in teacher_free_text_fields(t) {
        if let Some(code) = teacher_text_refusal(&field, Some(&text)) {
            return Err(blocked(code, Some(field)));
        }
    }
    Ok(())
}

fn this_year() -> i32 {
    DbTime::now().as_utc().year()
}

// ── Shared statements ────────────────────────────────────────────────────────────────────────────────────────────

async fn teacher_lock(tx: &mut Tx<'_>, profile_id: Uuid) -> Result<(), DbError> {
    tx.lock(&LockKey::text(format!("teacher:{profile_id}")))
        .await
}

struct Category {
    id: String,
    name: String,
    name_vi: Option<String>,
}

impl Category {
    fn names(&self) -> CategoryNames<'_> {
        CategoryNames {
            name: &self.name,
            name_vi: self.name_vi.as_deref(),
        }
    }
}

async fn teachers_category(db: &Db) -> Result<Category, SaveError> {
    let row: Option<(String, String, Option<String>)> =
        sqlx::query_as(r#"SELECT id, name, "nameVi" FROM "Category" WHERE slug = $1"#)
            .bind(TEACHERS_CATEGORY_SLUG)
            .fetch_optional(db)
            .await?;
    let (id, name, name_vi) = row.ok_or_else(|| {
        SaveError::Other(
            "teachers category row missing — run scripts/sync-categories.ts".to_owned(),
        )
    })?;
    Ok(Category { id, name, name_vi })
}

struct Storefront {
    id: String,
    name: String,
    trust_score: i32,
    trust_tier: String,
}

async fn storefront(db: &Db, owner: Uuid) -> Result<Option<Storefront>, DbError> {
    let row: Option<(String, String, i32, String)> = sqlx::query_as(
        r#"SELECT id, name, "trustScore", "trustTier" FROM "Seller" WHERE "ownerId" = $1"#,
    )
    .bind(owner)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(id, name, trust_score, trust_tier)| Storefront {
        id,
        name,
        trust_score,
        trust_tier,
    }))
}

/// The account's storefront, created with NO phone when it has none.
async fn seller_for(db: &Db, owner: Uuid, name: &str) -> Result<Storefront, SaveError> {
    if let Some(owned) = storefront(db, owner).await? {
        return Ok(owned);
    }
    let trust = initial_seller_trust(db, Some(owner)).await?;
    let id = cuid();
    let created = sqlx::query(
        r#"INSERT INTO "Seller" (id, name, phone, "ownerId", "verifiedSeller", rating, "reviewCount", "responseRate", "trustScore", "trustTier")
           VALUES ($1, $2, NULL, $3, false, 0, 0, 100, $4, $5)"#,
    )
    .bind(&id)
    .bind(name)
    .bind(owner)
    .bind(trust.trust_score)
    .bind(&trust.trust_tier)
    .execute(db.one_write())
    .await;
    match created {
        Ok(_) => Ok(Storefront {
            id,
            name: name.to_owned(),
            trust_score: trust.trust_score,
            trust_tier: trust.trust_tier,
        }),
        // Lost a create race to this same account: read the winner.
        Err(error) => storefront(db, owner)
            .await?
            .ok_or_else(|| SaveError::from(error)),
    }
}

/// Every school the private video was SENT to loses it; a pending ask stands.
async fn revoke_video_grants(
    tx: &mut Tx<'_>,
    listing_id: &str,
    profile_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE "TeacherVideoShare" s SET "revokedAt" = $1 FROM "Conversation" c
           WHERE c.id = s."conversationId" AND s."sharedAt" IS NOT NULL AND s."revokedAt" IS NULL
             AND c."listingId" = $2 AND c."sellerProfileId" = $3"#,
    )
    .bind(DbTime::now())
    .bind(listing_id)
    .bind(profile_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn tombstone(
    cx: &Cx,
    tx: &mut Tx<'_>,
    refs: &[TombstoneRef],
    reason: TombstoneReason,
) -> Result<(), SaveError> {
    deps::write_tombstones(cx, tx, refs, &reason, DbTime::now(), &Value::Null).await?;
    Ok(())
}

/// The tombstone of a copy's destination, committed before the upload.
async fn tombstone_pending(cx: &Cx, pending: &TombstoneRef) -> Result<(), SaveError> {
    let (cx2, refs) = (cx.clone(), vec![pending.clone()]);
    cx.db
        .transaction(move |tx| {
            Box::pin(async move {
                tombstone(&cx2, tx, &refs, TombstoneReason::TeacherVideoPending).await
            })
        })
        .await
}

fn private_ref(path: &str) -> TombstoneRef {
    TombstoneRef {
        bucket: TEACHER_VIDEOS_BUCKET.to_owned(),
        path: path.to_owned(),
    }
}

fn storage_url(cx: &Cx) -> &str {
    cx.config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap_or("")
}

/// A public object is named by its key, never by the URL; one of another bucket is left alone.
fn displaced_ref(cx: &Cx, d: &VideoRef) -> Option<TombstoneRef> {
    match d {
        VideoRef::Private { path } => Some(private_ref(path)),
        VideoRef::Public { url } => listing_object_key(url, storage_url(cx))
            .filter(|r| r.bucket == LISTING_VIDEOS_BUCKET)
            .map(|r| TombstoneRef {
                bucket: LISTING_VIDEOS_BUCKET.to_owned(),
                path: r.key,
            }),
    }
}

async fn refresh(cx: &Cx, paths: &[String]) {
    let mut purge = Purge::default();
    paths.iter().for_each(|p| purge.path(p));
    cx.bridge.refresh(&cx.db, purge).await;
}

// ── The storefront's name ────────────────────────────────────────────────────────────────────────────────────────

async fn rename_storefront(db: &Db, seller_id: &str, profile_id: Uuid) -> Result<bool, DbError> {
    let owner: Option<(Option<String>,)> =
        sqlx::query_as(r#"SELECT "accountType" FROM "Profile" WHERE id = $1"#)
            .bind(profile_id)
            .fetch_optional(db)
            .await?;
    let name: Option<(String,)> =
        sqlx::query_as(r#"SELECT "fullName" FROM "TeacherProfile" WHERE "profileId" = $1"#)
            .bind(profile_id)
            .fetch_optional(db)
            .await?;
    let individual = owner.is_some_and(|(kind,)| kind.is_none_or(|k| k == "individual"));
    let Some((name,)) = name.filter(|(n,)| individual && !n.is_empty()) else {
        return Ok(false);
    };
    // One statement: only while the storefront holds nothing but the teacher profile.
    let renamed = sqlx::query(
        r#"UPDATE "Seller" s SET name = $3 WHERE s.id = $1 AND s."ownerId" = $2 AND s.name <> $3
             AND NOT EXISTS (SELECT 1 FROM "Listing" l WHERE l."sellerId" = s.id AND l."listingType" <> $4)"#,
    )
    .bind(seller_id)
    .bind(profile_id)
    .bind(&name)
    .bind(TEACHER_LISTING_TYPE)
    .execute(db.one_write())
    .await?;
    Ok(renamed.rows_affected() > 0)
}

/// A teacher-only storefront of an individual carries the teacher's name. Never fails.
pub async fn sync_teacher_storefront_name(cx: &Cx, seller_id: &str, profile_id: Uuid) -> bool {
    match rename_storefront(&cx.db, seller_id, profile_id).await {
        Ok(true) => {
            refresh(cx, &[format!("/sellers/{seller_id}")]).await;
            true
        }
        Ok(false) => false,
        Err(error) => {
            report(error.to_string(), "teachers.storefront-name");
            false
        }
    }
}

// ── The full save ────────────────────────────────────────────────────────────────────────────────────────────────

/// The account that saves: its Profile row's id and email, never the session's email.
#[derive(Clone)]
pub struct Account {
    pub id: Uuid,
    pub email: Option<String>,
}

/// Which profile the form was loaded for, judged under the lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
    /// Callers outside the PUT route.
    Unchecked,
    /// The body says there is none: the save may only create.
    CreateOnly,
    Profile(String),
}

/// The one-time account step of a new account (`accountType: 'individual'`), written in the save's transaction.
#[derive(Clone, Debug)]
pub struct Onboard {
    pub tos_accepted_at: Option<DbTime>,
    pub tos_version: Option<String>,
    /// Give the account the teacher's name as its display name.
    pub name_if_none: bool,
}

/// The work a save starts and does not wait for. Each must return at once and run after the answer.
#[derive(Clone)]
pub struct AfterSave {
    /// `moderateListingById`.
    pub moderate: Arc<dyn Fn(String) + Send + Sync>,
    /// `warmTranslations`.
    pub warm: Arc<dyn Fn(Vec<String>) + Send + Sync>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedCover {
    pub cover_open: bool,
    pub cover_slots: Vec<String>,
    pub cover_areas: Vec<String>,
    pub cover_rate_vnd: Option<i32>,
    pub cover_confirmed_at: Option<DbTime>,
    pub cover_consent_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedVideo {
    pub on_request: bool,
    pub version: i32,
    pub has_private: bool,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub listing_id: String,
    pub teacher_profile_id: String,
    pub created: bool,
    pub live: bool,
    pub no_goal: bool,
    pub cover: SavedCover,
    pub video: SavedVideo,
    pub onboarded: bool,
}

struct Existing {
    listing_id: Option<String>,
    status: String,
    photo_url: Option<String>,
    waiver: PhoneWaiverBase,
}

fn waiver_base(row: &PgRow) -> Result<PhoneWaiverBase, sqlx::Error> {
    let phone: Option<String> = row.try_get("phone")?;
    let video: Option<String> = row.try_get("videoUrl")?;
    Ok(PhoneWaiverBase {
        phone: phone.is_some_and(|p| !trim(&p).is_empty()),
        match_email_opt_in: row.try_get("matchEmailOptIn")?,
        staff_contact_opt_in: row.try_get("staffContactOptIn")?,
        cover_open: row.try_get("coverOpen")?,
        public_video: video.is_some_and(|v| !v.is_empty()),
    })
}

async fn existing_profile(db: &Db, profile_id: Uuid) -> Result<Option<Existing>, SaveError> {
    let row = sqlx::query(
        r#"SELECT t."listingId", t.status, t."photoUrl", t."videoUrl", t."matchEmailOptIn", t."staffContactOptIn", t."coverOpen", p.phone
           FROM "TeacherProfile" t LEFT JOIN "TeacherPrivate" p ON p."teacherProfileId" = t.id WHERE t."profileId" = $1"#,
    )
    .bind(profile_id)
    .fetch_optional(db)
    .await?;
    let Some(row) = row else { return Ok(None) };
    Ok(Some(Existing {
        listing_id: row.try_get("listingId")?,
        status: row.try_get("status")?,
        photo_url: row.try_get("photoUrl")?,
        waiver: waiver_base(&row)?,
    }))
}

async fn video_state(db: &Db, profile_id: Uuid) -> Result<Option<(StoredVideo, i32)>, SaveError> {
    let row: Option<(bool, Option<String>, i32, Option<String>)> = sqlx::query_as(
        r#"SELECT t."videoOnRequest", t."videoUrl", t."videoVersion", p."videoPath"
           FROM "TeacherProfile" t LEFT JOIN "TeacherPrivate" p ON p."teacherProfileId" = t.id WHERE t."profileId" = $1"#,
    )
    .bind(profile_id)
    .fetch_optional(db)
    .await?;
    Ok(
        row.map(|(video_on_request, video_url, version, video_path)| {
            let stored = StoredVideo {
                video_on_request,
                video_url,
                video_path,
                video_version: f64::from(version),
            };
            (stored, version)
        }),
    )
}

/// The row under the account lock.
struct Locked {
    id: String,
    listing_id: Option<String>,
    cover: StoredCover,
    video_version: i32,
    years_experience: i32,
    teach_areas: Vec<String>,
    teach_areas_confirmed_at: Option<DbTime>,
    district_key: Option<String>,
    district: Option<String>,
    consent_public_version: Option<String>,
    match_email: OptIn,
    staff_contact: OptIn,
    identity_mark_on: bool,
    identity_mark_withdrawn_at: Option<DbTime>,
    waiver: PhoneWaiverBase,
}

async fn locked_profile(tx: &mut Tx<'_>, profile_id: Uuid) -> Result<Option<Locked>, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT t.id, t."listingId", t."coverOpen", t."coverSlots", t."coverAreas", t."coverRateVnd", t."coverConsentAt",
                  t."coverConsentVersion", t."coverConfirmedAt", t."coverWithdrawnAt", t."videoVersion", t."videoUrl",
                  t."yearsExperience", t."teachAreas", t."teachAreasConfirmedAt", t."currentDistrictKey", t."currentDistrict",
                  t."consentPublicVersion", t."matchEmailOptIn", t."matchEmailOptInAt", t."matchEmailNoticeVersion",
                  t."matchEmailWithdrawnAt", t."staffContactOptIn", t."staffContactOptInAt", t."staffContactNoticeVersion",
                  t."staffContactWithdrawnAt", t."identityMarkOn", t."identityMarkWithdrawnAt", p.phone
           FROM "TeacherProfile" t LEFT JOIN "TeacherPrivate" p ON p."teacherProfileId" = t.id WHERE t."profileId" = $1"#,
    )
    .bind(profile_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let opt = |on: &str, at: &str, version: &str, withdrawn: &str| -> Result<OptIn, sqlx::Error> {
        Ok(OptIn {
            on: row.try_get(on)?,
            at: row.try_get(at)?,
            version: row.try_get(version)?,
            withdrawn_at: row.try_get(withdrawn)?,
        })
    };
    Ok(Some(Locked {
        id: row.try_get("id")?,
        listing_id: row.try_get("listingId")?,
        cover: stored_cover(&row)?,
        video_version: row.try_get("videoVersion")?,
        years_experience: row.try_get("yearsExperience")?,
        teach_areas: strings(&row, "teachAreas")?,
        teach_areas_confirmed_at: row.try_get("teachAreasConfirmedAt")?,
        district_key: row.try_get("currentDistrictKey")?,
        district: row.try_get("currentDistrict")?,
        consent_public_version: row.try_get("consentPublicVersion")?,
        match_email: opt(
            "matchEmailOptIn",
            "matchEmailOptInAt",
            "matchEmailNoticeVersion",
            "matchEmailWithdrawnAt",
        )?,
        staff_contact: opt(
            "staffContactOptIn",
            "staffContactOptInAt",
            "staffContactNoticeVersion",
            "staffContactWithdrawnAt",
        )?,
        identity_mark_on: row.try_get("identityMarkOn")?,
        identity_mark_withdrawn_at: row.try_get("identityMarkWithdrawnAt")?,
        waiver: waiver_base(&row)?,
    }))
}

/// Everything the transaction of a full save needs, owned.
struct SaveTx {
    cx: Cx,
    who: Account,
    raw: Value,
    expect: Expect,
    onboard: Option<Onboard>,
    t: TeacherInput,
    goal_errors: Errors,
    hides: bool,
    category: Category,
    seller_id: String,
    seller_trust: i32,
    status: &'static str,
    pre_version: Option<i32>,
    /// `None`: the photo did not change and the stored crop stays.
    photo_focus: Option<Option<String>>,
    video_on_request: bool,
    video_changed: bool,
    revoke_grants: bool,
    displaced: Vec<TombstoneRef>,
    pending_copy: Option<TombstoneRef>,
    video_url: Option<String>,
    video_path: Option<String>,
}

struct Committed {
    saved: Saved,
    location: String,
    districts: Vec<Option<String>>,
}

async fn save_in_tx(s: SaveTx, tx: &mut Tx<'_>) -> Result<Committed, SaveError> {
    let who = s.who.id;
    // ONE SAVE AT A TIME PER ACCOUNT, and the row is read again under the lock.
    teacher_lock(tx, who).await?;
    let locked = locked_profile(tx, who).await?;
    let locked_id = locked.as_ref().map(|l| l.id.as_str());
    let expected_holds = match &s.expect {
        Expect::Unchecked => true,
        Expect::CreateOnly => locked_id.is_none(),
        Expect::Profile(id) => locked_id == Some(id.as_str()),
    };
    if !expected_holds {
        return Err(SaveError::ProfileChanged);
    }
    let t = &s.t;
    // A new profile always has a phone, and a profile that has one can never clear it.
    let phone_missing = t.phone.is_empty()
        && locked
            .as_ref()
            .is_none_or(|l| !phone_waived(Some(&l.waiver), t, s.hides));
    if phone_missing {
        return Err(invalid("phone", "required"));
    }
    assert_cover_base(cover_base_of(&s.raw), locked.as_ref().map(|l| &l.cover))?;
    // The video plan was made before the lock: an unchanged version proves nothing moved in between.
    if locked.as_ref().map(|l| l.video_version) != s.pre_version {
        return Err(SaveError::VideoConflict);
    }
    // The CV is attached by the save that creates the profile; an edit never reads either field.
    let mut cv_attach: Option<(String, String)> = None;
    if locked.is_none() {
        if cv_upload_unnamed(&s.raw) {
            return Err(invalid("cv", "expired"));
        }
        if let Some(token) = cv_upload_of(&s.raw) {
            let path = cv_path_for(&who.to_string(), token);
            let pending: Option<(String, DbTime)> = sqlx::query_as(
                r#"SELECT reason, "notBefore" FROM "StorageTombstone" WHERE bucket = $1 AND path = $2"#,
            )
            .bind(TEACHER_CVS_BUCKET)
            .bind(&path)
            .fetch_optional(&mut **tx)
            .await?;
            // With time left on its grace, so the sweep never meets a claimed one.
            let live = pending.is_some_and(|(reason, not_before)| {
                reason == "teacher_cv_pending"
                    && not_before.millis() - DbTime::now().millis() >= 10 * 60_000
            });
            if !live {
                return Err(invalid("cv", "expired"));
            }
            let name = s.raw.get("cvFileName").and_then(Value::as_str);
            cv_attach = Some((path, safe_cv_file_name(name)));
        }
    }
    // Facets and search text read the video from the FINAL state.
    let mut tc = s.t.clone();
    tc.video_url.clone_from(&s.video_url);
    tc.video_on_request = s.video_on_request;
    let no_goal = !has_teaching_goal(&tc);
    if no_goal && locked.is_none() {
        let errors = if s.goal_errors.is_empty() {
            Errors(vec![("jobTypes".to_owned(), "required")])
        } else {
            s.goal_errors.clone()
        };
        return Err(SaveError::Validation(errors));
    }
    let now = DbTime::now();
    // ALWAYS written: this save may have moved the areas the reach is derived from.
    let cover = cover_writes(&tc, locked.as_ref().map(|l| &l.cover), now, false);
    let email = opt_in_writes(
        tc.match_email_opt_in,
        locked.as_ref().map(|l| &l.match_email),
        now,
    );
    let calls = opt_in_writes(
        tc.staff_contact_opt_in,
        locked.as_ref().map(|l| &l.staff_contact),
        now,
    );
    let p = teacher_listing_projection(&tc, s.category.names());
    let price = teacher_card_price(&tc);
    let images = stringify(&json!([tc.photo_url])).map_err(|e| SaveError::Other(e.to_string()))?;
    let same_areas = locked
        .as_ref()
        .is_some_and(|l| l.teach_areas.join(",") == tc.teach_areas.join(","));
    let areas_confirmed = tc.teach_areas_confirmed || where_skipped(&tc);
    let fresh_public = locked
        .as_ref()
        .is_none_or(|l| l.consent_public_version.as_deref() != Some(PUBLISH_NOTICE_VERSION));
    let hide_at_publish = locked.is_none() && hidden_at_publish(&s.raw);

    // Every displaced object is tombstoned WITH the row change; what is now referenced loses its pending tombstone.
    if !s.displaced.is_empty() {
        tombstone(
            &s.cx,
            tx,
            &s.displaced,
            TombstoneReason::TeacherVideoReplaced,
        )
        .await?;
    }
    let attached = cv_attach
        .as_ref()
        .map(|(path, _)| (TEACHER_CVS_BUCKET, path.as_str()));
    let copied = s
        .pending_copy
        .as_ref()
        .map(|c| (c.bucket.as_str(), c.path.as_str()));
    for (bucket, path) in copied.into_iter().chain(attached) {
        sqlx::query(r#"DELETE FROM "StorageTombstone" WHERE bucket = $1 AND path = $2"#)
            .bind(bucket)
            .bind(path)
            .execute(&mut **tx)
            .await?;
    }
    let locked_listing = locked.as_ref().and_then(|l| l.listing_id.as_deref());
    if s.revoke_grants
        && let Some(listing) = locked_listing
    {
        revoke_video_grants(tx, listing, who).await?;
    }
    let listing_id = if let Some(id) = locked_listing {
        // ⛔ An edit NEVER PUBLISHES: `verified` is not touched and `status` only ever goes to 'hidden'.
        let written = sqlx::query(
            r#"UPDATE "Listing" SET title = $2, description = $3, price = $4, "priceUnit" = $5, currency = '₫', negotiable = false,
                 city = $6, district = $7, location = $8, images = $9, video = $10, "searchText" = $11, "categoryId" = $12,
                 "subcategorySlug" = $13, "listingType" = $14, attributes = CASE WHEN $15 THEN $16 ELSE attributes END,
                 "facetTokens" = $17, "salaryM" = $18, status = CASE WHEN $19 THEN 'hidden' ELSE status END, "updatedAt" = $20
               WHERE id = $1"#,
        )
        .bind(id)
        .bind(&p.title)
        .bind(&p.description)
        .bind(price.price)
        .bind(price.price_unit)
        .bind(&p.home.city)
        .bind(p.home.district)
        .bind(&p.home.location)
        .bind(&images)
        .bind(&s.video_url)
        .bind(&p.search_text)
        .bind(&s.category.id)
        .bind(p.subcategory_slug)
        .bind(TEACHER_LISTING_TYPE)
        .bind(s.photo_focus.is_some())
        .bind(s.photo_focus.clone().flatten())
        .bind(&p.facet_tokens)
        .bind(p.salary_m)
        .bind(no_goal)
        .bind(now)
        .execute(&mut **tx)
        .await?;
        if written.rows_affected() == 0 {
            return Err(SaveError::Other("the teacher listing is gone".to_owned()));
        }
        id.to_owned()
    } else {
        let id = cuid();
        let rank = browse_rank_score(
            &BrowseInput {
                trust: f64::from(s.seller_trust),
                posted_ms: now.millis(),
                featured: false,
                views: 0,
                contacts: 0,
            },
            now.millis(),
        );
        sqlx::query(
            r#"INSERT INTO "Listing" (id, title, description, price, "priceUnit", currency, negotiable, city, district, location,
                 images, video, "searchText", "categoryId", "subcategorySlug", "listingType", attributes, "facetTokens", "salaryM",
                 status, verified, "sellerId", "sellerTrustScore", "rankScore", "updatedAt")
               VALUES ($1, $2, $3, $4, $5, '₫', false, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, true, $19, $20, $21, $22)"#,
        )
        .bind(&id)
        .bind(&p.title)
        .bind(&p.description)
        .bind(price.price)
        .bind(price.price_unit)
        .bind(&p.home.city)
        .bind(p.home.district)
        .bind(&p.home.location)
        .bind(&images)
        .bind(&s.video_url)
        .bind(&p.search_text)
        .bind(&s.category.id)
        .bind(p.subcategory_slug)
        .bind(TEACHER_LISTING_TYPE)
        .bind(s.photo_focus.clone().flatten())
        .bind(&p.facet_tokens)
        .bind(p.salary_m)
        // A profile with no goal left is hidden, its first listing with it.
        .bind(if no_goal { "hidden" } else { s.status })
        .bind(&s.seller_id)
        .bind(s.seller_trust)
        .bind(rank)
        .bind(now)
        .execute(&mut **tx)
        .await?;
        id
    };

    let mirrors = teacher_mirrors(&tc, locked.as_ref().map(|l| l.years_experience));
    let confirmed_before = locked.as_ref().and_then(|l| l.teach_areas_confirmed_at);
    let areas_confirmed_at = if areas_confirmed && (!same_areas || confirmed_before.is_none()) {
        Some(now)
    } else {
        confirmed_before
    };
    // Already a whole date, the first of the month (`normalize_teacher_input`).
    let available_from = tc.available_from.as_deref().filter(|d| !d.is_empty());
    let experience = stringify(&tc.experience).map_err(|e| SaveError::Other(e.to_string()))?;
    let certificates = stringify(&tc.certificates).map_err(|e| SaveError::Other(e.to_string()))?;
    let lives_in = tc.lives_in;
    let lives_in = serde_json::to_value(lives_in).map_err(|e| SaveError::Other(e.to_string()))?;
    let english =
        serde_json::to_value(tc.english_level).map_err(|e| SaveError::Other(e.to_string()))?;
    let none_if_empty = |v: &str| (!v.is_empty()).then(|| v.to_owned());
    // $1..$61 in the order of the columns; the update keeps what an edit never writes.
    // updatedAt: the last of the list that the update sets.
    let row = sqlx::query(
        r#"INSERT INTO "TeacherProfile" AS t (id, "profileId", "listingId", "videoUrl", "fullName", headline, bio, "photoUrl",
             nationality, languages, "livesIn", "currentCity", "currentDistrictKey", "currentProvince", "teachAreas",
             "teachLanguages", "englishLevel", "experienceBand", "availableFrom", "jobTypes", "ageGroups", subjects, experience,
             "degreeLevel", "degreeMajor", "degreeInstitution", "degreeYear", certificates, "expectedSalaryM", "preferredCities",
             "openToOnline", "coverAreas", "nativeSpeaker", "yearsExperience", "currentDistrict", "situationVersion",
             "teachAreasConfirmedAt", "consentPublicVersion", "matchEmailOptIn", "matchEmailOptInAt", "matchEmailNoticeVersion",
             "matchEmailWithdrawnAt", "staffContactOptIn", "staffContactOptInAt", "staffContactNoticeVersion",
             "staffContactWithdrawnAt", "videoOnRequest", "coverOpen", "coverSlots", "coverRateVnd", "coverConfirmedAt",
             "coverConsentAt", "coverConsentVersion", "coverWithdrawnAt", "consentPublicAt", "consentAt", "videoVersion",
             "identityMarkOn", "identityMarkWithdrawnAt", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19::text::timestamp(3), $20,
             $21, $22, $23::text::jsonb, $24, $25, $26, $27, $28::text::jsonb, $29, $30, $31, $32, $33, $34, $35, $36, $37, $38,
             $39, $40, $41, $42, $43, $44, $45, $46, $47, $48, $49, $50, $51, $52, $53, $54, $55, $55, $56, $57, $58, $55)
           ON CONFLICT ("profileId") DO UPDATE SET
             ("listingId", "videoUrl", "fullName", headline, bio, "photoUrl", nationality, languages, "livesIn", "currentCity",
              "currentDistrictKey", "currentProvince", "teachAreas", "teachLanguages", "englishLevel", "experienceBand",
              "availableFrom", "jobTypes", "ageGroups", subjects, experience, "degreeLevel", "degreeMajor", "degreeInstitution",
              "degreeYear", certificates, "expectedSalaryM", "preferredCities", "openToOnline", "coverAreas", "nativeSpeaker",
              "yearsExperience", "currentDistrict", "situationVersion", "teachAreasConfirmedAt", "consentPublicVersion",
              "matchEmailOptIn", "matchEmailOptInAt", "matchEmailNoticeVersion", "matchEmailWithdrawnAt", "staffContactOptIn",
              "staffContactOptInAt", "staffContactNoticeVersion", "staffContactWithdrawnAt", "videoOnRequest", "coverOpen",
              "coverSlots", "coverRateVnd", "coverConfirmedAt", "coverConsentAt", "coverConsentVersion", "coverWithdrawnAt",
              "consentAt", "updatedAt")
           = (excluded."listingId", excluded."videoUrl", excluded."fullName", excluded.headline, excluded.bio, excluded."photoUrl",
              excluded.nationality, excluded.languages, excluded."livesIn", excluded."currentCity", excluded."currentDistrictKey",
              excluded."currentProvince", excluded."teachAreas", excluded."teachLanguages", excluded."englishLevel",
              excluded."experienceBand", excluded."availableFrom", excluded."jobTypes", excluded."ageGroups", excluded.subjects,
              excluded.experience, excluded."degreeLevel", excluded."degreeMajor", excluded."degreeInstitution",
              excluded."degreeYear", excluded.certificates, excluded."expectedSalaryM", excluded."preferredCities",
              excluded."openToOnline", excluded."coverAreas", excluded."nativeSpeaker", excluded."yearsExperience",
              excluded."currentDistrict", excluded."situationVersion", excluded."teachAreasConfirmedAt",
              excluded."consentPublicVersion", excluded."matchEmailOptIn", excluded."matchEmailOptInAt",
              excluded."matchEmailNoticeVersion", excluded."matchEmailWithdrawnAt", excluded."staffContactOptIn",
              excluded."staffContactOptInAt", excluded."staffContactNoticeVersion", excluded."staffContactWithdrawnAt",
              excluded."videoOnRequest", excluded."coverOpen", excluded."coverSlots", excluded."coverRateVnd",
              excluded."coverConfirmedAt", excluded."coverConsentAt", excluded."coverConsentVersion", excluded."coverWithdrawnAt",
              excluded."consentAt", excluded."updatedAt"),
             "consentPublicAt" = CASE WHEN $59 THEN excluded."consentPublicAt" ELSE t."consentPublicAt" END,
             status = CASE WHEN $60 THEN 'hidden' ELSE t.status END,
             "videoVersion" = t."videoVersion" + $61
           RETURNING id, "coverOpen", "coverSlots", "coverAreas", "coverRateVnd", "coverConfirmedAt", "coverConsentVersion",
             "videoVersion", "videoOnRequest""#,
    )
    .bind(cuid())
    .bind(who)
    .bind(&listing_id)
    .bind(&s.video_url)
    .bind(&tc.full_name)
    .bind(&tc.headline)
    .bind(&tc.bio)
    .bind(&tc.photo_url)
    .bind(&tc.nationality)
    .bind(&tc.languages)
    .bind(lives_in.as_str().map(str::to_owned))
    .bind(&tc.current_city)
    .bind(none_if_empty(&tc.current_district_key))
    .bind(none_if_empty(&tc.current_province))
    .bind(&tc.teach_areas)
    .bind(&tc.teach_languages)
    .bind(english.as_str().map(str::to_owned))
    .bind(&tc.experience_band)
    .bind(available_from)
    .bind(&tc.job_types)
    .bind(&tc.age_groups)
    .bind(&tc.subjects)
    .bind(experience)
    .bind(&tc.degree_level)
    .bind(none_if_empty(&tc.degree_major))
    .bind(none_if_empty(&tc.degree_institution))
    .bind(tc.degree_year)
    .bind(certificates)
    .bind(tc.expected_salary_m)
    .bind(&mirrors.preferred_cities)
    .bind(mirrors.open_to_online)
    // `coverWrites` is spread after the mirrors: its areas win, and they are the same reach.
    .bind(&cover.cover_areas)
    .bind(mirrors.native_speaker)
    .bind(mirrors.years_experience)
    .bind(mirrors.current_district)
    .bind(TEACHER_SITUATION_VERSION)
    .bind(areas_confirmed_at)
    .bind(PUBLISH_NOTICE_VERSION)
    .bind(email.on)
    .bind(email.at)
    .bind(&email.version)
    .bind(email.withdrawn_at)
    .bind(calls.on)
    .bind(calls.at)
    .bind(&calls.version)
    .bind(calls.withdrawn_at)
    .bind(s.video_on_request)
    .bind(cover.cover_open)
    .bind(&cover.cover_slots)
    .bind(cover.cover_rate_vnd)
    .bind(cover.cover_confirmed_at)
    .bind(cover.cover_consent_at)
    .bind(&cover.cover_consent_version)
    .bind(cover.cover_withdrawn_at)
    .bind(now)
    .bind(i32::from(s.video_changed))
    // A create leaves the column's default; an edit never writes it.
    .bind(false)
    .bind(hide_at_publish.then_some(now))
    .bind(fresh_public)
    .bind(no_goal)
    .bind(i32::from(s.video_changed))
    .fetch_one(&mut **tx)
    .await?;
    let teacher_profile_id: String = row.try_get("id")?;
    // A delete takes no lock: the upsert may have made a fresh row after the read above.
    if let Expect::Profile(id) = &s.expect
        && *id != teacher_profile_id
    {
        return Err(SaveError::ProfileChanged);
    }

    // The card's "Identity verified" tick follows the name. Fail closed, never fail the save.
    let mark = MarkInput {
        profile_id: who,
        full_name: Some(tc.full_name.clone()),
        identity_mark_on: locked.as_ref().is_some_and(|l| l.identity_mark_on),
        identity_mark_withdrawn_at: match &locked {
            Some(l) => l.identity_mark_withdrawn_at,
            None => hide_at_publish.then_some(now),
        },
    };
    sqlx::query("SAVEPOINT identity_mark")
        .execute(&mut **tx)
        .await?;
    let shown = match mark_shown_for(&mut **tx, &mark, now).await {
        Ok(shown) => {
            sqlx::query("RELEASE SAVEPOINT identity_mark")
                .execute(&mut **tx)
                .await?;
            shown
        }
        Err(error) => {
            sqlx::query("ROLLBACK TO SAVEPOINT identity_mark")
                .execute(&mut **tx)
                .await?;
            report(error.to_string(), "teachers.save.identityMark");
            false
        }
    };
    write_mark_card(tx, &listing_id, shown).await?;

    // The CV only in the create: an edit's update never touches it.
    let phone = none_if_empty(&tc.phone);
    let (cv_path, cv_file_name) = cv_attach.unzip();
    sqlx::query(
        r#"INSERT INTO "TeacherPrivate" ("teacherProfileId", phone, email, "videoPath", "cvPath", "cvFileName", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7)
           ON CONFLICT ("teacherProfileId") DO UPDATE SET phone = excluded.phone, email = excluded.email,
             "videoPath" = excluded."videoPath", "updatedAt" = excluded."updatedAt""#,
    )
    .bind(&teacher_profile_id)
    .bind(phone)
    .bind(&s.who.email)
    .bind(&s.video_path)
    .bind(cv_path)
    .bind(cv_file_name)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    // Cover off deletes the Zalo number.
    let zalo = WithdrawZalo {
        profile_id: who,
        teacher_profile_id: &teacher_profile_id,
        cover_open: cover.cover_open,
        actor_ip: None,
        by_sweep: false,
    };
    withdraw_zalo_for_cover_off(tx, zalo).await?;
    sqlx::query(r#"DELETE FROM "TeacherDraft" WHERE "profileId" = $1"#)
        .bind(who)
        .execute(&mut **tx)
        .await?;
    // The account step commits with the profile or not at all; a type chosen meanwhile is never overwritten.
    let onboarded = match &s.onboard {
        Some(o) => {
            let name = utf16_truncate(trim(&tc.full_name), 80);
            sqlx::query(
                r#"UPDATE "Profile" SET "accountType" = 'individual', "tosAcceptedAt" = COALESCE($2, "tosAcceptedAt"),
                     "tosVersion" = COALESCE($3, "tosVersion"), "displayName" = CASE WHEN $4 THEN $5 ELSE "displayName" END,
                     "updatedAt" = $6
                   WHERE id = $1 AND "accountType" IS NULL"#,
            )
            .bind(who)
            .bind(o.tos_accepted_at)
            .bind(&o.tos_version)
            .bind(o.name_if_none)
            .bind(none_if_empty(&name))
            .bind(now)
            .execute(&mut **tx)
            .await?
            .rows_affected()
                > 0
        }
        None => false,
    };
    // Read inside the transaction, so nothing after the commit can fail the request.
    let live: Option<(String, bool)> =
        sqlx::query_as(r#"SELECT status, verified FROM "Listing" WHERE id = $1"#)
            .bind(&listing_id)
            .fetch_optional(&mut **tx)
            .await?;
    // A default left on, on record: last, so no profile is saved without it.
    if locked.is_none() {
        let d = opt_in_defaults_of(&s.raw);
        let match_email = tc.match_email_opt_in && d.match_email;
        let staff_call = tc.staff_contact_opt_in && d.staff_call;
        if match_email || staff_call {
            sqlx::query("SELECT set_config('lock_timeout', '2000ms', true)")
                .execute(&mut **tx)
                .await?;
            let subject = who.to_string();
            let detail = json!({
                "matchEmail": match_email, "staffCall": staff_call, "aiNotice": AI_NOTICE_VERSION,
                "teacherProfileId": teacher_profile_id,
                "source": if d.reported { "form" } else { "unreported" },
            });
            let entry = AuditInput {
                actor_type: ActorType::User,
                actor_id: Some(&subject),
                actor_ip: None,
                action: "teacher.optins.default",
                subject_type: SubjectType::Profile,
                subject_id: &subject,
                detail: &detail,
                legal_basis: None,
            };
            append_audit(tx, entry).await?;
        }
    }
    let mut districts = district_pages_of(
        locked
            .as_ref()
            .map(|l| (l.district_key.as_deref(), l.district.as_deref())),
    );
    districts.push(Some(tc.current_district_key.clone()));
    Ok(Committed {
        saved: Saved {
            listing_id,
            teacher_profile_id,
            // Set by the caller, from its read before the lock.
            created: false,
            live: live.is_some_and(|(status, verified)| status == "active" && verified),
            no_goal,
            cover: SavedCover {
                cover_open: row.try_get("coverOpen")?,
                cover_slots: strings(&row, "coverSlots")?,
                cover_areas: strings(&row, "coverAreas")?,
                cover_rate_vnd: row.try_get("coverRateVnd")?,
                cover_confirmed_at: row.try_get("coverConfirmedAt")?,
                cover_consent_version: row.try_get("coverConsentVersion")?,
            },
            video: SavedVideo {
                on_request: row.try_get("videoOnRequest")?,
                version: row.try_get("videoVersion")?,
                has_private: s.video_path.as_deref().is_some_and(|p| !p.is_empty()),
                url: s.video_url,
            },
            onboarded,
        },
        location: p.home.location,
        districts,
    })
}

/// Create or update the caller's teacher profile and its listing.
///
/// `ai` and `pixels` are those of the photo check; without `ai` a new photo is saved unchecked, and the log says so.
///
/// # Errors
/// Every refusal of the TypeScript; see [`SaveError`].
#[allow(clippy::too_many_arguments)]
pub async fn save_teacher_profile(
    cx: &Cx,
    ai: Option<&GoogleGenAI>,
    pixels: &impl Pixels,
    after: &AfterSave,
    who: &Account,
    raw: &Value,
    expect: Expect,
    onboard: Option<Onboard>,
) -> Result<Saved, SaveError> {
    // ⛔ First: nothing below runs for a review seat.
    if is_review_seat_email(who.email.as_deref()) {
        return Err(SaveError::ReviewSeat);
    }
    // A body with no teach-area list is a tab from before the redesign.
    if is_legacy_teacher_body(raw) {
        return Err(SaveError::ProfileChanged);
    }
    if !notice_is(raw, "publishNotice", PUBLISH_NOTICE_VERSION) {
        return Err(SaveError::NoticeChanged(Notice::Publish));
    }
    if cover_part_of(raw) != CoverPart::All {
        return Err(invalid("coverOpen", "incomplete"));
    }
    let mut parsed = normalize_teacher_input(raw);
    let cover_shown = notice_is(raw, "coverNotice", COVER_CONSENT_VERSION);
    if parsed.cover_open && parsed.cover_consent && !cover_shown {
        return Err(SaveError::NoticeChanged(Notice::Cover));
    }
    if !cover_shown {
        parsed.cover_consent = false;
    }
    let t = normalize_for_save(&parsed);
    if (t.match_email_opt_in || t.staff_contact_opt_in)
        && !notice_is(raw, "aiNotice", AI_NOTICE_VERSION)
    {
        return Err(SaveError::NoticeChanged(Notice::Ai));
    }
    let all = validate_teacher_input(&t, &TEACHER_STEPS, this_year());
    let (goal_errors, mut errors) = split_goal_errors(all);
    let photo = t.photo_url.as_ref().map_or(Value::Null, |u| json!(u));
    if !is_listing_image_url(&photo, storage_url(cx)) {
        errors.set("photoUrl", "required");
    }
    // `parseVideoField` as far as this file asks it: is the address one it would set?
    let video_set = t.video_url.clone();
    let video_set = video_set.filter(|url| is_canonical_video_url(url, &cx.config));
    if t.video_url.as_deref().is_some_and(|u| !u.is_empty()) && video_set.is_none() {
        errors.set("videoUrl", "invalid");
    }
    // A body that does not claim a create may be an edit that only withdraws: judged once the profile is read.
    if expect != Expect::CreateOnly && errors.get("phone") == Some("required") {
        errors.0.retain(|(key, _)| key != "phone");
    }
    if expect == Expect::CreateOnly && cv_upload_unnamed(raw) {
        errors.set("cv", "expired");
    }
    if !errors.is_empty() {
        let mut merged = goal_errors;
        for (key, code) in errors.0 {
            merged.set(key, code);
        }
        return Err(SaveError::Validation(merged));
    }
    if !goal_errors.is_empty() && expect == Expect::CreateOnly {
        return Err(SaveError::Validation(goal_errors));
    }
    screen_teacher_texts(&t)?;

    assert_seller_may_publish(cx, Some(who.id), false, None).await?;
    let (seller, category, existing) = tokio::join!(
        seller_for(&cx.db, who.id, &t.full_name),
        teachers_category(&cx.db),
        existing_profile(&cx.db, who.id)
    );
    let (seller, category, existing) = (seller?, category?, existing?);
    if seller.trust_tier == "restricted" {
        return Err(blocked(PublishBlockCode::AccountRestricted, None));
    }
    let hides = !goal_errors.is_empty() || !has_teaching_goal(&t);
    if let Some(e) = &existing
        && t.phone.is_empty()
        && !phone_waived(Some(&e.waiver), &t, hides)
    {
        return Err(invalid("phone", "required"));
    }
    if existing.is_none() && t.phone.is_empty() && !matches!(expect, Expect::Profile(_)) {
        return Err(invalid("phone", "required"));
    }

    // A NEW photo needs a passing verdict. Fail closed; before the video's copy, so a refusal costs none.
    let mut photo_focus = None;
    if existing.as_ref().is_none_or(|e| e.photo_url != t.photo_url) {
        let url = t.photo_url.as_deref().unwrap_or("");
        let verdict = teacher_photo_verdict(cx, ai, pixels, who.id, url, PhotoBudget::Save)
            .await
            .map_err(|e| SaveError::PhotoCheckUnavailable(e.why))?;
        let key = teacher_photo_key(cx, url);
        let focus_y = match verdict {
            PhotoResult::Off => {
                report(
                    "teacher photo check off: no Vertex client".to_owned(),
                    "teachers.photo.checkOff",
                );
                None
            }
            PhotoResult::Refused(reason) => {
                if let Some(key) = &key {
                    record_photo_refusal(&cx.db, who.id, key, reason).await;
                }
                return Err(invalid("photoUrl", reason.as_str()));
            }
            PhotoResult::Ok { focus_y } => focus_y,
        };
        photo_focus = Some(photo_focus_attributes(key.as_deref(), focus_y));
    }

    // THE INTRO VIDEO: planned against the stored state; any bucket copy runs BEFORE the transaction.
    let pre = video_state(&cx.db, who.id).await?;
    let pre_stored = pre.as_ref().map(|(stored, _)| stored);
    let body = VideoBody {
        video_on_request: raw.get("videoOnRequest").map(|v| *v == Value::Bool(true)),
        video_url: video_set,
        video_base: raw.get("videoBase").and_then(Value::as_f64),
    };
    let stored_url = pre_stored.and_then(|s| s.video_url.as_deref());
    // Ownership is asked only of a NEW url.
    let fresh = body
        .video_url
        .as_deref()
        .filter(|u| !u.is_empty() && Some(*u) != stored_url);
    let owns = match fresh {
        Some(url) => owns_public_video(cx, url, &who.id.to_string()).await,
        None => false,
    };
    let plan = plan_video_change(pre_stored, &body, |u| Some(u) == fresh && owns);
    let VideoPlan {
        changed,
        video_on_request: on_request,
        home,
        displaced,
        revoke_grants,
    } = plan.map_err(|refusal| match refusal {
        VideoRefusal::VideoNotOwned => invalid("videoUrl", "not_owned"),
        VideoRefusal::VideoChanged => SaveError::VideoConflict,
    })?;
    // The copy's destination is tombstoned FIRST, so a crash after the upload cannot orphan it.
    let mut pending_copy = None;
    let (video_url, video_path) = match home {
        VideoHome::None => (None, None),
        VideoHome::Private {
            path,
            copy_from_public: None,
        } => (None, Some(path)),
        VideoHome::Private {
            copy_from_public: Some(source),
            ..
        } => {
            let path =
                private_video_path_for(&who.id.to_string(), &source).ok_or_else(no_random)?;
            let pending = private_ref(&path);
            tombstone_pending(cx, &pending).await?;
            if !copy_public_video_to_private(cx, &source, &path).await {
                return Err(SaveError::VideoStore);
            }
            pending_copy = Some(pending);
            (None, Some(path))
        }
        VideoHome::Public {
            url,
            copy_from_private: None,
        } => (Some(url), None),
        VideoHome::Public {
            copy_from_private: Some(source),
            ..
        } => {
            let key = public_video_key_for(&source).ok_or_else(no_random)?;
            let pending = TombstoneRef {
                bucket: LISTING_VIDEOS_BUCKET.to_owned(),
                path: key.clone(),
            };
            tombstone_pending(cx, &pending).await?;
            let url = copy_private_video_to_public(cx, &source, &key, &who.id.to_string()).await;
            let url = url.filter(|u| !u.is_empty()).ok_or(SaveError::VideoStore)?;
            pending_copy = Some(pending);
            (Some(url), None)
        }
    };

    let state = SaveTx {
        cx: cx.clone(),
        who: who.clone(),
        raw: raw.clone(),
        expect,
        onboard,
        t: t.clone(),
        goal_errors,
        hides,
        category,
        seller_id: seller.id.clone(),
        seller_trust: seller.trust_score,
        status: match &existing {
            Some(e) if e.status == "hidden" => "hidden",
            _ => "active",
        },
        pre_version: pre.as_ref().map(|(_, version)| *version),
        photo_focus,
        video_on_request: on_request,
        video_changed: changed,
        revoke_grants,
        displaced: displaced
            .iter()
            .filter_map(|d| displaced_ref(cx, d))
            .collect(),
        pending_copy,
        video_url,
        video_path,
    };
    let done = cx
        .db
        .transaction(move |tx| Box::pin(save_in_tx(state, tx)))
        .await?;
    let Committed {
        mut saved,
        location,
        districts,
    } = done;
    saved.created = existing
        .as_ref()
        .and_then(|e| e.listing_id.as_deref())
        .is_none_or(str::is_empty);
    // ⛔ COMMITTED FROM HERE: nothing below may fail the request.
    (after.moderate)(saved.listing_id.clone());
    (after.warm)(
        [t.headline.clone(), t.bio.clone(), location]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect(),
    );
    deps::revalidate_teacher_pages(cx, Some(&saved.listing_id), &districts).await;
    if seller.name != t.full_name {
        let (cx2, id, profile_id) = (cx.clone(), seller.id, who.id);
        cx.db.spawn_tracked(
            "teachers.storefront-name",
            Duration::from_secs(30),
            async move {
                sync_teacher_storefront_name(&cx2, &id, profile_id).await;
            },
        );
    }
    purge_displaced(cx, displaced, "teachers.video.purge");
    Ok(saved)
}

/// The displaced objects go now, reference-checked; what this does not finish, the tombstone sweep does. `op`: the name of a failure.
fn purge_displaced(cx: &Cx, displaced: Vec<VideoRef>, op: &'static str) {
    let mut urls = Vec::new();
    let mut paths = Vec::new();
    for d in displaced {
        match d {
            VideoRef::Public { url } => urls.push(url),
            VideoRef::Private { path } => paths.push(path),
        }
    }
    if urls.is_empty() && paths.is_empty() {
        return;
    }
    let cx2 = cx.clone();
    cx.db
        .spawn_tracked(op, Duration::from_secs(120), async move {
            if let Err(error) = purge_now(&cx2, &urls, &paths).await {
                report(error, op);
            }
        });
}

async fn purge_now(cx: &Cx, urls: &[String], paths: &[String]) -> Result<(), String> {
    let mut settled: Vec<TombstoneRef> = Vec::new();
    if !urls.is_empty() {
        let purged = purge_storage_objects(cx, urls)
            .await
            .map_err(|e| e.to_string())?;
        let refs = purged.get("settled").cloned().unwrap_or_else(|| json!([]));
        settled = serde_json::from_value(refs).map_err(|e| e.to_string())?;
    }
    let removed = remove_unreferenced_private_videos(cx, paths)
        .await
        .map_err(|e| e.to_string())?;
    settled.extend(removed);
    if !settled.is_empty() {
        deps::clear_tombstones(cx, &settled)
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ── The cover panel ──────────────────────────────────────────────────────────────────────────────────────────────

/// What a cover save answers.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverSaved {
    pub cover_open: bool,
    pub confirmed_at: Option<DbTime>,
    pub cover_slots: Vec<String>,
    pub cover_areas: Vec<String>,
    pub cover_rate_vnd: Option<i64>,
    pub hidden: bool,
    pub live: bool,
}

/// A stored row by column name, as `teacher_input_of_row` wants it.
const ROW_AS_JSON: &str = r#"SELECT to_jsonb(t) || jsonb_build_object('availableFrom', to_char(t."availableFrom", 'YYYY-MM-DD')) AS doc,
       t.id, t."listingId", t."currentDistrictKey", t."currentDistrict", t."jobTypes", t."expectedSalaryM", t."situationVersion",
       t."coverOpen", t."coverSlots", t."coverAreas", t."coverRateVnd", t."coverConsentAt", t."coverConsentVersion",
       t."coverConfirmedAt", t."coverWithdrawnAt"
  FROM "TeacherProfile" t WHERE t."profileId" = $1"#;

struct CoverTx {
    live: bool,
    hidden: bool,
    listing_id: Option<String>,
    districts: Vec<Option<String>>,
    cover: CoverColumns,
}

async fn cover_in_tx(
    tx: &mut Tx<'_>,
    profile_id: Uuid,
    raw: Value,
    category: Category,
) -> Result<Option<CoverTx>, SaveError> {
    teacher_lock(tx, profile_id).await?;
    let row = sqlx::query(ROW_AS_JSON)
        .bind(profile_id)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(row) = row else { return Ok(None) };
    let stored = stored_cover(&row)?;
    assert_cover_base(cover_base_of(&raw), Some(&stored))?;
    // The cover fields from the body, the rest of the profile as stored.
    let fields = normalize_cover_fields(&raw);
    let mut t = teacher_input_of_row(&row.try_get::<Value, _>("doc")?);
    t.cover_open = fields.cover_open;
    t.cover_slots = fields.cover_slots;
    t.cover_rate_vnd = fields.cover_rate_vnd;
    t.cover_consent = fields.cover_consent && notice_is(&raw, "coverNotice", COVER_CONSENT_VERSION);
    let found = validate_teacher_input(&t, &[Step::Cover], this_year());
    let (goal, other) = split_goal_errors(found);
    if !other.is_empty() {
        let mut merged = goal;
        for (key, code) in other.0 {
            merged.set(key, code);
        }
        return Err(SaveError::Validation(merged));
    }
    let hidden = !has_teaching_goal(&t);
    let now = DbTime::now();
    // A cover-only save IS the teacher confirming their availability.
    let cover = cover_writes(&t, Some(&stored), now, true);
    let id: String = row.try_get("id")?;
    sqlx::query(
        r#"UPDATE "TeacherProfile" SET "coverOpen" = $2, "coverSlots" = $3, "coverAreas" = $4, "coverRateVnd" = $5,
             "coverConfirmedAt" = $6, "coverConsentAt" = $7, "coverConsentVersion" = $8, "coverWithdrawnAt" = $9,
             status = CASE WHEN $10 THEN 'hidden' ELSE status END, "updatedAt" = $11
           WHERE id = $1"#,
    )
    .bind(&id)
    .bind(cover.cover_open)
    .bind(&cover.cover_slots)
    .bind(&cover.cover_areas)
    .bind(cover.cover_rate_vnd)
    .bind(cover.cover_confirmed_at)
    .bind(cover.cover_consent_at)
    .bind(&cover.cover_consent_version)
    .bind(cover.cover_withdrawn_at)
    .bind(hidden)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    let zalo = WithdrawZalo {
        profile_id,
        teacher_profile_id: &id,
        cover_open: cover.cover_open,
        actor_ip: None,
        by_sweep: false,
    };
    withdraw_zalo_for_cover_off(tx, zalo).await?;
    let listing_id: Option<String> = row.try_get("listingId")?;
    let mut live = false;
    if let Some(listing) = &listing_id {
        let written: Option<(String, bool)> = if row
            .try_get::<Option<i32>, _>("situationVersion")?
            .is_none()
        {
            // A row the backfill has not migrated: only the cover part of what the old code wrote is changed.
            let old: Option<(Option<String>, Option<String>)> = sqlx::query_as(
                r#"SELECT "facetTokens", "searchText" FROM "Listing" WHERE id = $1"#,
            )
            .bind(listing)
            .fetch_optional(&mut **tx)
            .await?;
            let (tokens, search) = old.unwrap_or_default();
            let stripped = without_cover_facets(tokens.as_deref(), search.as_deref());
            sqlx::query_as(
                r#"UPDATE "Listing" SET "facetTokens" = $2, "searchText" = $3,
                     status = CASE WHEN $4 THEN 'hidden' ELSE status END, "updatedAt" = $5
                   WHERE id = $1 RETURNING status, verified"#,
            )
            .bind(listing)
            .bind(stripped.facet_tokens)
            .bind(stripped.search_text)
            .bind(hidden)
            .bind(now)
            .fetch_optional(&mut **tx)
            .await?
        } else {
            let price = teacher_card_price_from_saved(
                &strings(&row, "jobTypes")?,
                row.try_get("expectedSalaryM")?,
                cover.cover_open,
                cover.cover_rate_vnd,
            );
            sqlx::query_as(
                r#"UPDATE "Listing" SET "facetTokens" = $2, "searchText" = $3, price = $4, "priceUnit" = $5, negotiable = false,
                     status = CASE WHEN $6 THEN 'hidden' ELSE status END, "updatedAt" = $7
                   WHERE id = $1 RETURNING status, verified"#,
            )
            .bind(listing)
            .bind(teacher_facet_tokens(&t))
            .bind(teacher_search_text(&t, category.names()))
            .bind(price.price)
            .bind(price.price_unit)
            .bind(hidden)
            .bind(now)
            .fetch_optional(&mut **tx)
            .await?
        };
        let (status, verified) =
            written.ok_or_else(|| SaveError::Other("the teacher listing is gone".to_owned()))?;
        live = status == "active" && verified;
    }
    let key: Option<String> = row.try_get("currentDistrictKey")?;
    let district: Option<String> = row.try_get("currentDistrict")?;
    Ok(Some(CoverTx {
        live,
        hidden,
        listing_id,
        districts: district_pages_of(Some((key.as_deref(), district.as_deref()))),
        cover,
    }))
}

/// Save only the cover availability. `None` when the caller has no profile. Never sets `verified` or shows a row.
///
/// # Errors
/// The refusals of the TypeScript.
pub async fn save_teacher_cover(
    cx: &Cx,
    profile_id: Uuid,
    raw: &Value,
) -> Result<Option<CoverSaved>, SaveError> {
    if cover_part_of(raw) != CoverPart::All {
        return Err(invalid("coverOpen", "incomplete"));
    }
    let fields = normalize_cover_fields(raw);
    if fields.cover_open
        && fields.cover_consent
        && !notice_is(raw, "coverNotice", COVER_CONSENT_VERSION)
    {
        return Err(SaveError::NoticeChanged(Notice::Cover));
    }
    // Showing cover publicly is publishing: the same gates.
    if fields.cover_open {
        assert_publish_gates(cx, profile_id).await?;
    }
    let category = teachers_category(&cx.db).await?;
    let body = raw.clone();
    let done = cx
        .db
        .transaction(move |tx| Box::pin(cover_in_tx(tx, profile_id, body, category)))
        .await?;
    let Some(done) = done else { return Ok(None) };
    deps::revalidate_teacher_pages(cx, done.listing_id.as_deref(), &done.districts).await;
    Ok(Some(CoverSaved {
        cover_open: done.cover.cover_open,
        confirmed_at: done.cover.cover_confirmed_at,
        cover_slots: done.cover.cover_slots,
        cover_areas: done.cover.cover_areas,
        // A whole number within 0..=100,000,000 (`normalize_cover_fields`).
        cover_rate_vnd: done.cover.cover_rate_vnd.map(|r| r as i64),
        hidden: done.hidden,
        live: done.live,
    }))
}

async fn assert_publish_gates(cx: &Cx, profile_id: Uuid) -> Result<(), SaveError> {
    assert_seller_may_publish(cx, Some(profile_id), false, None).await?;
    let seller = storefront(&cx.db, profile_id).await?;
    if seller.is_some_and(|s| s.trust_tier == "restricted") {
        return Err(blocked(PublishBlockCode::AccountRestricted, None));
    }
    Ok(())
}

// ── "Identity verified" ──────────────────────────────────────────────────────────────────────────────────────────

/// The switch's stamps as the wire carries them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stamps {
    pub at: Option<String>,
    pub withdrawn_at: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MarkRequest {
    pub on: bool,
    /// A show carries the stamps the form loaded; a hide needs none.
    pub base: Option<Stamps>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkSaved {
    pub identity_mark: MarkState,
    pub stamps: Stamps,
}

/// The same instant, however it is spelled; or both absent.
fn same_stamp(sent: Option<&str>, stored: Option<DbTime>) -> bool {
    match (sent, stored) {
        (None, None) => true,
        (Some(sent), Some(stored)) => {
            js_compat::date::parse(sent).is_ok_and(|ms| ms == stored.millis() as f64)
        }
        _ => false,
    }
}

struct MarkTx {
    saved: MarkSaved,
    listing_id: Option<String>,
    districts: Vec<Option<String>>,
    purge: bool,
}

async fn mark_in_tx(
    tx: &mut Tx<'_>,
    profile_id: Uuid,
    req: MarkRequest,
) -> Result<Option<MarkTx>, SaveError> {
    teacher_lock(tx, profile_id).await?;
    let row = sqlx::query(
        r#"SELECT id, "listingId", "currentDistrictKey", "currentDistrict", "fullName", "identityMarkOn", "identityMarkWithdrawnAt",
                  "identityMarkAt"
           FROM "TeacherProfile" WHERE "profileId" = $1"#,
    )
    .bind(profile_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let mut mark = MarkInput {
        profile_id,
        full_name: Some(row.try_get("fullName")?),
        identity_mark_on: row.try_get("identityMarkOn")?,
        identity_mark_withdrawn_at: row.try_get("identityMarkWithdrawnAt")?,
    };
    let mut at: Option<DbTime> = row.try_get("identityMarkAt")?;
    // A show is made over exactly the state the form showed, or not at all.
    if req.on
        && !req.base.as_ref().is_some_and(|b| {
            same_stamp(b.at.as_deref(), at)
                && same_stamp(b.withdrawn_at.as_deref(), mark.identity_mark_withdrawn_at)
        })
    {
        return Err(SaveError::IdentityMarkConflict);
    }
    let now = DbTime::now();
    // Only an act that changes the last act is written.
    let write = req.on == mark_hidden(&mark);
    if write {
        let id: String = row.try_get("id")?;
        let statement = if req.on {
            mark.identity_mark_on = true;
            at = Some(now);
            sqlx::query(
                r#"UPDATE "TeacherProfile" SET "identityMarkOn" = true, "identityMarkAt" = $2, "identityMarkNoticeVersion" = $3,
                     "updatedAt" = $2 WHERE id = $1"#,
            )
            .bind(id)
            .bind(now)
            .bind(IDENTITY_MARK_NOTICE_VERSION)
        } else {
            mark.identity_mark_on = false;
            mark.identity_mark_withdrawn_at = Some(now);
            sqlx::query(
                r#"UPDATE "TeacherProfile" SET "identityMarkOn" = false, "identityMarkWithdrawnAt" = $2, "updatedAt" = $2
                   WHERE id = $1"#,
            )
            .bind(id)
            .bind(now)
        };
        statement.execute(&mut **tx).await?;
    }
    // A HIDE READS NOTHING ABOUT THE IDENTITY: a read that failed would roll the hide back.
    let identity_mark = if req.on {
        mark_state(&mut **tx, &mark, now).await?
    } else {
        MarkState {
            shown: false,
            reason: Some(eno_trust::teachers_identity_mark::MarkReason::Hidden),
        }
    };
    let listing_id: Option<String> = row.try_get("listingId")?;
    let moved = match &listing_id {
        Some(listing) => write_mark_card(tx, listing, identity_mark.shown).await?,
        None => false,
    };
    let key: Option<String> = row.try_get("currentDistrictKey")?;
    let district: Option<String> = row.try_get("currentDistrict")?;
    Ok(Some(MarkTx {
        saved: MarkSaved {
            identity_mark,
            stamps: Stamps {
                at: at.map(|t| t.to_string()),
                withdrawn_at: mark.identity_mark_withdrawn_at.map(|t| t.to_string()),
            },
        },
        listing_id,
        districts: district_pages_of(Some((key.as_deref(), district.as_deref()))),
        // A repeated hide is a no-op.
        purge: write || moved,
    }))
}

/// Save only the "Identity verified" switch. `None` when the caller has no profile. A hide always succeeds.
///
/// # Errors
/// [`SaveError::IdentityMarkConflict`] for a show over a newer state.
pub async fn save_teacher_identity_mark(
    cx: &Cx,
    profile_id: Uuid,
    req: MarkRequest,
) -> Result<Option<MarkSaved>, SaveError> {
    let done = cx
        .db
        .transaction(move |tx| Box::pin(mark_in_tx(tx, profile_id, req)))
        .await?;
    let Some(done) = done else { return Ok(None) };
    if done.purge {
        deps::revalidate_teacher_pages(cx, done.listing_id.as_deref(), &done.districts).await;
    }
    Ok(Some(done.saved))
}

// ── Removing the private video ───────────────────────────────────────────────────────────────────────────────────

struct VideoGone {
    path: String,
    listing_id: Option<String>,
    video: SavedVideo,
}

/// Profile id, listing, `videoOnRequest`, `videoVersion`, private path.
type VideoRow = (String, Option<String>, bool, i32, Option<String>);

async fn delete_video_in_tx(
    cx: Cx,
    tx: &mut Tx<'_>,
    profile_id: Uuid,
    base: Option<f64>,
    expect: String,
) -> Result<Option<VideoGone>, SaveError> {
    teacher_lock(tx, profile_id).await?;
    let row: Option<VideoRow> = sqlx::query_as(
        r#"SELECT t.id, t."listingId", t."videoOnRequest", t."videoVersion", p."videoPath"
           FROM "TeacherProfile" t LEFT JOIN "TeacherPrivate" p ON p."teacherProfileId" = t.id WHERE t."profileId" = $1"#,
    )
    .bind(profile_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((id, listing_id, _, version, path)) = row else {
        return Ok(None);
    };
    // Another profile under the lock starts its versions low: `base` alone could match it.
    if id != expect {
        return Err(SaveError::VideoConflict);
    }
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    if base != Some(f64::from(version)) {
        return Err(SaveError::VideoConflict);
    }
    let refs = [private_ref(&path)];
    tombstone(&cx, tx, &refs, TombstoneReason::TeacherVideoReplaced).await?;
    let now = DbTime::now();
    sqlx::query(
        r#"UPDATE "TeacherPrivate" SET "videoPath" = NULL, "updatedAt" = $2 WHERE "teacherProfileId" = $1"#,
    )
    .bind(&id)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    let (version, on_request): (i32, bool) = sqlx::query_as(
        r#"UPDATE "TeacherProfile" SET "videoVersion" = "videoVersion" + 1, "updatedAt" = $2 WHERE id = $1
           RETURNING "videoVersion", "videoOnRequest""#,
    )
    .bind(&id)
    .bind(now)
    .fetch_one(&mut **tx)
    .await?;
    if let Some(listing) = &listing_id {
        revoke_video_grants(tx, listing, profile_id).await?;
    }
    Ok(Some(VideoGone {
        path,
        listing_id,
        video: SavedVideo {
            on_request,
            version,
            has_private: false,
            url: None,
        },
    }))
}

/// Remove the PRIVATE intro video. `None` when there is none.
///
/// # Errors
/// [`SaveError::VideoConflict`] for another profile or an older version.
pub async fn delete_teacher_video(
    cx: &Cx,
    profile_id: Uuid,
    base: Option<f64>,
    expect_teacher_profile_id: &str,
) -> Result<Option<SavedVideo>, SaveError> {
    let (cx2, expect) = (cx.clone(), expect_teacher_profile_id.to_owned());
    let done = cx
        .db
        .transaction(move |tx| Box::pin(delete_video_in_tx(cx2, tx, profile_id, base, expect)))
        .await?;
    let Some(done) = done else { return Ok(None) };
    let gone = vec![VideoRef::Private { path: done.path }];
    purge_displaced(cx, gone, "teachers.video.deletePurge");
    let mut paths = Vec::new();
    if let Some(listing) = &done.listing_id {
        paths.push(format!("/listings/{listing}"));
    }
    paths.push(format!("/c/{TEACHERS_CATEGORY_SLUG}"));
    refresh(cx, &paths).await;
    Ok(Some(done.video))
}

// ── Visibility and delete ────────────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeacherStatus {
    Live,
    Hidden,
}

struct Pages {
    id: String,
    listing_id: Option<String>,
    key: Option<String>,
    district: Option<String>,
}

/// Profile id, listing, district key, district.
type PagesRow = (String, Option<String>, Option<String>, Option<String>);

async fn pages_of(db: &Db, profile_id: Uuid) -> Result<Option<Pages>, DbError> {
    let row: Option<PagesRow> = sqlx::query_as(
        r#"SELECT id, "listingId", "currentDistrictKey", "currentDistrict" FROM "TeacherProfile" WHERE "profileId" = $1"#,
    )
    .bind(profile_id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(id, listing_id, key, district)| Pages {
        id,
        listing_id,
        key,
        district,
    }))
}

async fn status_in_tx(
    tx: &mut Tx<'_>,
    profile_id: Uuid,
    id: String,
    listing_id: Option<String>,
    status: TeacherStatus,
) -> Result<(), SaveError> {
    let live = status == TeacherStatus::Live;
    if live {
        // The goal, judged under the saves' lock on the row as stored.
        teacher_lock(tx, profile_id).await?;
        let row = sqlx::query(ROW_AS_JSON)
            .bind(profile_id)
            .fetch_optional(&mut **tx)
            .await?;
        if let Some(row) = row
            && row.try_get::<String, _>("id")? == id
            && !has_teaching_goal(&teacher_input_of_row(&row.try_get::<Value, _>("doc")?))
        {
            return Err(SaveError::NoGoal);
        }
    }
    // A row moderation or an identity hold pulled stays down: it can be hidden, never republished.
    let moved = match &listing_id {
        Some(listing) => sqlx::query(
            r#"UPDATE "Listing" SET status = $2, "updatedAt" = $3 WHERE id = $1 AND verified AND NOT "identityHold""#,
        )
        .bind(listing)
        .bind(if live { "active" } else { "hidden" })
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?
        .rows_affected(),
        None => 0,
    };
    // "live" is recorded only when the listing really went live.
    if live && moved == 0 {
        return Err(blocked(PublishBlockCode::AccountRestricted, None));
    }
    let written =
        sqlx::query(r#"UPDATE "TeacherProfile" SET status = $2, "updatedAt" = $3 WHERE id = $1"#)
            .bind(&id)
            .bind(if live { "live" } else { "hidden" })
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
    if written.rows_affected() == 0 {
        return Err(SaveError::Other("the teacher profile is gone".to_owned()));
    }
    Ok(())
}

/// Show or hide the caller's profile. `false` when there is none. Hiding is never refused and takes no lock.
///
/// # Errors
/// The publish gates and [`SaveError::NoGoal`] when showing.
pub async fn set_teacher_status(
    cx: &Cx,
    profile_id: Uuid,
    status: TeacherStatus,
) -> Result<bool, SaveError> {
    let Some(tp) = pages_of(&cx.db, profile_id).await? else {
        return Ok(false);
    };
    if status == TeacherStatus::Live {
        assert_publish_gates(cx, profile_id).await?;
    }
    let (id, listing) = (tp.id, tp.listing_id.clone());
    cx.db
        .transaction(move |tx| Box::pin(status_in_tx(tx, profile_id, id, listing, status)))
        .await?;
    let districts = district_pages_of(Some((tp.key.as_deref(), tp.district.as_deref())));
    deps::revalidate_teacher_pages(cx, tp.listing_id.as_deref(), &districts).await;
    Ok(true)
}

async fn delete_in_tx(
    cx: Cx,
    tx: &mut Tx<'_>,
    profile_id: Uuid,
    id: String,
    listing_id: Option<String>,
    refs: Vec<TombstoneRef>,
) -> Result<(), SaveError> {
    if !refs.is_empty() {
        tombstone(&cx, tx, &refs, TombstoneReason::TeacherProfileDeleted).await?;
    }
    // No profile, no "Identity verified": an open report only HID the listing.
    if let Some(listing) = &listing_id {
        write_mark_card(tx, listing, false).await?;
    }
    sqlx::query(r#"DELETE FROM "TeacherProfile" WHERE id = $1"#)
        .bind(&id)
        .execute(&mut **tx)
        .await?;
    for statement in [
        r#"DELETE FROM "TeacherJobDmConsent" WHERE "profileId" = $1"#,
        r#"DELETE FROM "TeacherJobDm" WHERE "profileId" = $1"#,
        r#"DELETE FROM "TeacherJobDmDay" WHERE "profileId" = $1"#,
        r#"DELETE FROM "TeacherDraft" WHERE "profileId" = $1"#,
    ] {
        sqlx::query(statement)
            .bind(profile_id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// Delete the caller's teacher profile. `false` when there is none.
///
/// # Errors
/// When the listing's delete or the transaction fails.
pub async fn delete_teacher_profile(cx: &Cx, profile_id: Uuid) -> Result<bool, SaveError> {
    let Some(tp) = pages_of(&cx.db, profile_id).await? else {
        return Ok(false);
    };
    let private: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        r#"SELECT "cvPath", "videoPath" FROM "TeacherPrivate" WHERE "teacherProfileId" = $1"#,
    )
    .bind(&tp.id)
    .fetch_optional(&cx.db)
    .await?;
    let (cv, video) = private.unwrap_or_default();
    let refs: Vec<TombstoneRef> = [(TEACHER_CVS_BUCKET, cv), (TEACHER_VIDEOS_BUCKET, video)]
        .into_iter()
        .filter_map(|(bucket, path)| {
            path.filter(|p| !p.is_empty()).map(|path| TombstoneRef {
                bucket: bucket.to_owned(),
                path,
            })
        })
        .collect();
    // The listing first, through the core: an open report turns it into a hide.
    if let Some(listing) = &tp.listing_id {
        deps::delete_listing_core(cx, listing).await?;
    }
    let (cx2, id, listing) = (cx.clone(), tp.id, tp.listing_id.clone());
    cx.db
        .transaction(move |tx| Box::pin(delete_in_tx(cx2, tx, profile_id, id, listing, refs)))
        .await?;
    let districts = district_pages_of(Some((tp.key.as_deref(), tp.district.as_deref())));
    deps::revalidate_teacher_pages(cx, tp.listing_id.as_deref(), &districts).await;
    Ok(true)
}

#[cfg(test)]
#[path = "publish_tests.rs"]
mod tests;
