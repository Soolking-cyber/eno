//! `src/lib/brand-category.ts`; unit `area:search#1`, note `area-search-1.md`.
//!
//! `dominantCategories` and `brandHref` serve pages only and stay in TypeScript (decision 9).
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_core::cx::Error;
use eno_core::edition_scope::ListingScope;
use eno_db::sqlx::{Postgres, QueryBuilder};
use eno_db::{Db, DbError};

use crate::search_suggest_suggest_entities::live_with;

/// The category where this brand has the most live listings, rentals counted only when nothing else is there.
///
/// # Errors
/// The database fails.
pub async fn dominant_category(
    db: &Db,
    scope: &ListingScope,
    brand: &str,
) -> Result<Option<String>, Error> {
    let top = async |exclude_rent: bool| -> Result<Option<String>, DbError> {
        let text = |value: &str| Scalar::Text(value.to_owned());
        let mut tests = vec![ListingWhere::Is(
            Column::BrandSlug,
            Test::Equals(text(brand)),
        )];
        if exclude_rent {
            tests.push(ListingWhere::Is(
                Column::ListingType,
                Test::Differs(text("rent")),
            ));
        }
        let filter = scope.and_onto(live_with(tests));
        let mut q =
            QueryBuilder::<Postgres>::new(r#"SELECT l."categoryId" FROM "Listing" l WHERE "#);
        filter.push_sql(&mut q, "l");
        q.push(r#" GROUP BY l."categoryId" ORDER BY count(*) DESC, l."categoryId" LIMIT 1"#);
        Ok(q.build_query_scalar().fetch_optional(db).await?)
    };
    let mut id = top(true).await?;
    if id.is_none() {
        id = top(false).await?;
    }
    let Some(id) = id.filter(|id| !id.is_empty()) else {
        return Ok(None);
    };
    let slug: Option<String> =
        eno_db::sqlx::query_scalar(r#"SELECT slug FROM "Category" WHERE id = $1"#)
            .bind(id)
            .fetch_optional(db)
            .await
            .map_err(DbError::from)?;
    Ok(slug)
}
