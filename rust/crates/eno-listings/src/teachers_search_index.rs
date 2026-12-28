//! `src/lib/teachers/search-index.ts`; unit `shared:lib/teachers#10`, note `shared-lib_teachers-10.md`.
//!
//! The verdict of `teachers_search_floor.rs` over the rows. `teacherSitemapScope` is written out where it is used, in `sitemap.rs`.
//!
//! `schools_ask_tests.rs` of eno-teachers compares both functions with the TypeScript, on one set of rows with its own.

#![warn(unused, clippy::all, clippy::todo)]

use eno_core::edition_scope::{EditionScope, ScopeError};
use eno_db::{Db, DbError, sqlx};

use crate::teachers_search_floor::{SearchFacts, teacher_public_video, teacher_search_verdict};

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    id: String,
    video: Option<String>,
    /// `None`: a listing without a teacher.
    full_name: Option<String>,
    bio: Option<String>,
    video_url: Option<String>,
    video_on_request: Option<bool>,
    hide_from_search: Option<bool>,
}

impl Row {
    fn searchable(&self) -> bool {
        let facts = self.full_name.as_deref().map(|name| SearchFacts {
            name,
            bio: self.bio.as_deref(),
            public_video: teacher_public_video(
                self.video_on_request,
                self.video_url.as_deref(),
                self.video.as_deref(),
            ),
            hide_from_search: self.hide_from_search,
        });
        teacher_search_verdict(facts.as_ref()).is_ok()
    }
}

/// The teachers' listings search engines may have, by id.
///
/// ⚠️ Without the sellers of the edition: the TypeScript leaves the desks' listings out here, and its one caller leaves them out a second
/// time. That caller, `submitted_listing_filter`, still does.
///
/// # Errors
/// The database's.
pub async fn searchable_teacher_listing_ids(db: &Db) -> Result<Vec<String>, DbError> {
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT l.id, l.video, tp."fullName", tp.bio, tp."videoUrl", tp."videoOnRequest", tp."hideFromSearch"
             FROM "Listing" l LEFT JOIN "TeacherProfile" tp ON tp."listingId" = l.id
            WHERE l."listingType" = 'teacher' AND l.verified AND l.status = 'active' ORDER BY l.id"#,
    )
    .fetch_all(db)
    .await?;
    let ids = rows.into_iter().filter(Row::searchable).map(|row| row.id);
    Ok(ids.collect())
}

/// `storefrontTeacherRobots`: whether a seller's page says `noindex, follow`. It does when all it has is teachers search engines may not
/// have. `products` is what else it shows.
///
/// # Errors
/// The desks cannot be resolved, or a read fails.
pub async fn storefront_teacher_noindex(
    db: &Db,
    scope: &EditionScope,
    seller_id: &str,
    products: i64,
) -> Result<bool, ScopeError> {
    if products > 0 {
        return Ok(false);
    }
    let seller = scope.scoped_listing(None, true).await?.seller;
    let (only, never) = seller.map_or((None, None), |seller| (seller.r#in, seller.not_in));
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT l.id, l.video, tp."fullName", tp.bio, tp."videoUrl", tp."videoOnRequest", tp."hideFromSearch"
             FROM "Listing" l LEFT JOIN "TeacherProfile" tp ON tp."listingId" = l.id
            WHERE l."sellerId" = $1 AND l."listingType" = 'teacher' AND l.verified AND l.status = 'active'
              AND ($2::text[] IS NULL OR l."sellerId" = ANY($2)) AND ($3::text[] IS NULL OR l."sellerId" <> ALL($3))"#,
    )
    .bind(seller_id)
    .bind(only)
    .bind(never)
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    Ok(!rows.is_empty() && !rows.iter().any(Row::searchable))
}
