//! `src/lib/listing-counters.ts`; unit `area:listings#4`, note `area-listings-4.md`.
//!
//! A counter is not an edit: `updatedAt` is the sitemap's lastmod and stays. Each call answers the number of rows it changed, 0 for
//! an id that is gone. It takes any executor, so the contact reveal can bump inside its own transaction.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbError;
use eno_db::sqlx::{self, PgExecutor};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListingCounter {
    Views,
    SavedCount,
    ContactCount,
}

/// +1 on one counter.
pub async fn bump_listing_counter<'e>(
    ex: impl PgExecutor<'e>,
    id: &str,
    c: ListingCounter,
) -> Result<u64, DbError> {
    let query = match c {
        // updatedAt: a view is not an edit of the listing.
        ListingCounter::Views => {
            sqlx::query(r#"UPDATE "Listing" SET "views" = "views" + 1 WHERE "id" = $1"#)
        }
        // updatedAt: a save is not an edit of the listing.
        ListingCounter::SavedCount => {
            sqlx::query(r#"UPDATE "Listing" SET "savedCount" = "savedCount" + 1 WHERE "id" = $1"#)
        }
        // updatedAt: a contact reveal is not an edit of the listing.
        ListingCounter::ContactCount => sqlx::query(
            r#"UPDATE "Listing" SET "contactCount" = "contactCount" + 1 WHERE "id" = $1"#,
        ),
    };
    Ok(query.bind(id).execute(ex).await?.rows_affected())
}

/// −1 on `savedCount`, never below 0.
pub async fn drop_listing_save<'e>(ex: impl PgExecutor<'e>, id: &str) -> Result<u64, DbError> {
    // updatedAt: an unsave is not an edit of the listing.
    let query = sqlx::query(
        r#"UPDATE "Listing" SET "savedCount" = GREATEST("savedCount" - 1, 0) WHERE "id" = $1"#,
    );
    Ok(query.bind(id).execute(ex).await?.rows_affected())
}
