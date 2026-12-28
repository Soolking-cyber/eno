//! `src/lib/teachers/identity-mark-card.ts`; unit `shared:lib/teachers#2`, note `shared-lib_teachers-2.md`.
//!
//! `Listing.identityMarkNotice`: the version of the rule under which the "Identity verified" mark was last found shown, or NULL. Lists of
//! cards read it because they cannot ask for every teacher's identity.
//!
//! ⛔ Only this file writes a value into it. ⛔ Nothing here refreshes a page: the caller does, after its commit.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::listing_removed::LISTING_REMOVED;
use eno_base::teachers_constants::IDENTITY_MARK_NOTICE_VERSION;
use eno_core::teachers_revalidate::district_pages_of;
use eno_db::{Db, DbError, DbTime, LockKey, Tx};
use uuid::Uuid;

use crate::teachers_identity_mark::{MarkInput, mark_state};
pub use crate::teachers_identity_mark::{MarkReason, MarkState, mark_hidden};

/// Writes one listing's value and says whether it changed. A removed listing never gets one, because the removal blanks the person off it
/// without the teacher's lock; clearing always works.
pub async fn write_mark_card(tx: &mut Tx<'_>, listing: &str, shown: bool) -> Result<bool, DbError> {
    let value = shown.then_some(IDENTITY_MARK_NOTICE_VERSION);
    // updatedAt: a cache of what the card shows is not an edit.
    let written = sqlx::query(
        r#"UPDATE "Listing" SET "identityMarkNotice" = $1::text
           WHERE "id" = $2 AND "identityMarkNotice" IS DISTINCT FROM $1::text AND ($1::text IS NULL OR "status" <> $3)"#,
    )
    .bind(value)
    .bind(listing)
    .bind(LISTING_REMOVED)
    .execute(&mut **tx)
    .await?;
    Ok(written.rows_affected() > 0)
}

/// What a sync found and did. `reason` and `hidden` are for the server, never for a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkCardSync {
    pub listing_id: String,
    /// The district pages the teacher is on.
    pub districts: Vec<Option<String>>,
    pub changed: bool,
    pub shown: bool,
    pub reason: Option<MarkReason>,
    pub hidden: bool,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Teacher {
    #[sqlx(flatten)]
    mark: MarkInput,
    listing_id: Option<String>,
    current_district_key: Option<String>,
    current_district: Option<String>,
}

/// Works out one teacher's value anew. `None` without a teacher profile or without a listing.
///
/// It takes the lock of the teacher's saves first, so that of a save and a revocation the later one sees the other. ⛔ Never call it inside
/// a transaction that holds this lock: it has a connection of its own and would wait for itself.
pub async fn sync_mark_card(
    db: &Db,
    profile: Uuid,
    now: DbTime,
) -> Result<Option<MarkCardSync>, DbError> {
    db.transaction(move |tx| {
        Box::pin(async move {
            tx.lock(&LockKey::text(format!("teacher:{profile}")))
                .await?;
            let teacher: Option<Teacher> = sqlx::query_as(
                r#"SELECT "profileId", "fullName", "identityMarkOn", "identityMarkWithdrawnAt",
                          "listingId", "currentDistrictKey", "currentDistrict"
                   FROM "TeacherProfile" WHERE "profileId" = $1"#,
            )
            .bind(profile)
            .fetch_optional(&mut **tx)
            .await?;
            let Some(teacher) = teacher else {
                return Ok(None);
            };
            let Some(listing_id) = teacher.listing_id.filter(|id| !id.is_empty()) else {
                return Ok(None);
            };
            let state = mark_state(&mut **tx, &teacher.mark, now).await?;
            let changed = write_mark_card(tx, &listing_id, state.shown).await?;
            let district = (
                teacher.current_district_key.as_deref(),
                teacher.current_district.as_deref(),
            );
            Ok(Some(MarkCardSync {
                listing_id,
                districts: district_pages_of(Some(district)),
                changed,
                shown: state.shown,
                reason: state.reason,
                hidden: mark_hidden(&teacher.mark),
            }))
        })
    })
    .await
}

/// Clears the value of every listing that no teacher profile stands behind any more, and returns the ids for the caller to refresh.
pub async fn clear_orphan_marks(db: &Db) -> Result<Vec<String>, DbError> {
    // updatedAt: a cache of what the card shows is not an edit.
    Ok(sqlx::query_scalar(
        r#"UPDATE "Listing" SET "identityMarkNotice" = NULL
           WHERE "identityMarkNotice" IS NOT NULL
             AND NOT EXISTS (SELECT 1 FROM "TeacherProfile" tp WHERE tp."listingId" = "Listing"."id")
           RETURNING "id""#,
    )
    .fetch_all(db.one_write())
    .await?)
}

/// How many [`clear_orphan_marks`] would clear.
pub async fn count_orphan_marks(db: &Db) -> Result<i32, DbError> {
    Ok(sqlx::query_scalar(
        r#"SELECT count(*)::int FROM "Listing"
           WHERE "identityMarkNotice" IS NOT NULL
             AND NOT EXISTS (SELECT 1 FROM "TeacherProfile" tp WHERE tp."listingId" = "Listing"."id")"#,
    )
    .fetch_one(db)
    .await?)
}

#[cfg(test)]
#[path = "teachers_identity_mark_tests.rs"]
mod tests;
