//! `src/lib/teachers/identity-mark-card.ts`; unit `shared:lib/teachers#2`, note `shared-lib_teachers-2.md`.
//!
//! `Listing.identityMarkNotice`: the version of the rule under which the "Identity verified" mark was last found shown, or NULL. Lists of
//! cards read it because they cannot ask for every teacher's identity.
//!
//! ⛔ Only this file writes a value into it. ⛔ Nothing here refreshes a page: the caller does, after its commit.
#![warn(unused, clippy::all, clippy::todo)]

use eno_core::teachers_revalidate::district_pages_of;
use eno_db::{Db, DbError, DbTime, LockKey, Tx};
use sqlx::PgExecutor;
use uuid::Uuid;

use crate::teachers_identity_mark::{MarkInput, mark_state_for_card};
pub use crate::teachers_identity_mark::{MarkReason, MarkState, mark_hidden};

/// Writes the value of one teacher's listing and says whether it changed. A removed listing never gets one, because the removal blanks the person
/// off it without the teacher's lock; clearing always works. The statement is in the database (scripts/rust-login-timers-2.sql), which refuses a
/// mark that no identity check allows.
async fn write_mark_card(tx: &mut Tx<'_>, teacher: Uuid, shown: bool) -> Result<bool, DbError> {
    let written = sqlx::query_scalar("SELECT set_identity_mark($1, $2)")
        .bind(teacher)
        .bind(shown);
    Ok(written.fetch_one(&mut **tx).await?)
}

/// What a sync found and did. `hidden` is for the server, never for a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkCardSync {
    pub listing_id: String,
    /// The district pages the teacher is on.
    pub districts: Vec<Option<String>>,
    pub changed: bool,
    pub shown: bool,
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
    db.transaction(move |tx| Box::pin(async move { sync_mark_card_in(tx, profile, now).await }))
        .await
}

/// [`sync_mark_card`] inside a transaction, which holds the lock of the teacher's saves from here to its end.
pub async fn sync_mark_card_in(
    tx: &mut Tx<'_>,
    profile: Uuid,
    now: DbTime,
) -> Result<Option<MarkCardSync>, DbError> {
    tx.lock(&LockKey::text(format!("teacher:{profile}")))
        .await?;
    let teacher: Option<Teacher> = sqlx::query_as(
        r#"SELECT "profileId", "fullName", "identityMarkOn", "identityMarkWithdrawnAt", "listingId", "currentDistrictKey", "currentDistrict"
             FROM teacher_mark_of($1)"#,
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
    let state = mark_state_for_card(&mut **tx, &teacher.mark, now).await?;
    let changed = write_mark_card(tx, profile, state.shown).await?;
    let district = (
        teacher.current_district_key.as_deref(),
        teacher.current_district.as_deref(),
    );
    Ok(Some(MarkCardSync {
        listing_id,
        districts: district_pages_of(Some(district)),
        changed,
        shown: state.shown,
        hidden: mark_hidden(&teacher.mark),
    }))
}

/// Clears the value of every listing that no teacher profile stands behind any more, and returns the ids for the caller to refresh.
pub async fn clear_orphan_marks(ex: impl PgExecutor<'_>) -> Result<Vec<String>, DbError> {
    let cleared = sqlx::query_scalar("SELECT clear_orphan_marks()");
    Ok(cleared.fetch_all(ex).await?)
}

/// How many [`clear_orphan_marks`] would clear.
pub async fn count_orphan_marks(db: &Db) -> Result<i32, DbError> {
    let count = sqlx::query_scalar("SELECT count_orphan_marks()");
    Ok(count.fetch_one(db).await?)
}

/// The functions of the database behind the marks, for a throwaway one. The recordings were made at another time than now.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) async fn load_functions(admin: &mut sqlx::PgConnection) {
    let functions = include_str!("../../../../scripts/rust-login-timers-2.sql")
        .lines()
        .filter(|line| !line.ends_with("-- the clock"))
        .collect::<Vec<_>>()
        .join("\n");
    sqlx::raw_sql(sqlx::AssertSqlSafe(functions))
        .execute(admin)
        .await
        .unwrap();
}

#[cfg(test)]
#[path = "teachers_identity_mark_tests.rs"]
mod tests;
