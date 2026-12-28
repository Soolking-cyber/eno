//! `src/lib/teachers/search-visibility.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.
//!
//! "Hide my profile from search engines", the teacher's own switch.

#![warn(unused, clippy::all, clippy::todo)]

use eno_bridge::Purge;
use eno_core::cx::Cx;
use eno_db::{DbError, sqlx};
use uuid::Uuid;

/// The switch as it is now; `None` without a profile. A real change refreshes the profile's page, and never moves `updatedAt`. Goes on to
/// its end when the visitor leaves.
///
/// # Errors
/// The database's. A page that could not be refreshed is no error.
pub async fn set_teacher_search_hidden(
    cx: &Cx,
    profile: Uuid,
    hidden: bool,
) -> Result<Option<bool>, DbError> {
    let own = cx.clone();
    cx.db
        .run_to_end(async move {
            // updatedAt: kept, as in the TypeScript.
            let changed: Option<Option<String>> = sqlx::query_scalar(
                r#"UPDATE "TeacherProfile" SET "hideFromSearch" = $2
                    WHERE "profileId" = $1 AND "hideFromSearch" IS DISTINCT FROM $2 RETURNING "listingId""#,
            )
            .bind(profile)
            .bind(hidden)
            .fetch_optional(own.db.one_write())
            .await?;
            let Some(listing) = changed else {
                // It stood so already, or there is no profile.
                return Ok(sqlx::query_scalar(
                    r#"SELECT "hideFromSearch" FROM "TeacherProfile" WHERE "profileId" = $1"#,
                )
                .bind(profile)
                .fetch_optional(&own.db)
                .await?);
            };
            if let Some(listing) = listing.filter(|id| !id.is_empty()) {
                let mut pages = Purge::default();
                pages.listing(&listing);
                own.bridge.refresh(&own.db, pages).await;
            }
            Ok(Some(hidden))
        })
        .await
}

#[cfg(test)]
#[path = "search_visibility_tests.rs"]
mod tests;
