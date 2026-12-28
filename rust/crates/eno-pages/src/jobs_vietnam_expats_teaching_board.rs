//! What `src/app/[lang]/jobs-vietnam-expats/teaching-board.tsx` reads; unit `gap-pages#2`, note `gap-pages-2.md`.
//!
//! `board.ts` stays in TypeScript: it drops closed and refused jobs and writes every line. So the rows go out unfiltered.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::teach_guides_registry::vn_today;
use eno_core::edition_scope::{EditionScope, RequestMemo, ScopeError, SellerFilter};
use eno_db::{Db, DbError, DbTime, float15};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::jobs_vietnam_expats_landing_target::LANDING_TARGET;

/// `BOARD_MAX`
const BOARD_MAX: i64 = 400;

/// The attributes the board prints or judges by.
const ATTRIBUTES: [&str; 3] = ["employer", "salaryText", "applyBy"];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TeachingBoard {
    /// The day in Vietnam, `YYYY-MM-DD`.
    pub day: String,
    /// All jobs of the page, also those past the board's length: the page's `robots` counts them.
    pub live: i64,
    /// The newest first.
    pub jobs: Vec<TeachingJob>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeachingJob {
    pub id: String,
    pub title: String,
    pub city: String,
    /// `ATTRIBUTES`, each only where it is a text.
    pub attributes: Map<String, Value>,
    pub price: f64,
    pub price_unit: String,
    pub currency: String,
    /// The job is on another site. Its address is not sent.
    pub linked: bool,
    pub seller: JobSeller,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JobSeller {
    pub name: String,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    id: String,
    title: String,
    city: String,
    attributes: Option<String>,
    price: f64,
    price_unit: String,
    currency: String,
    linked: bool,
    seller_name: String,
    live: i64,
}

/// `loadTeachingBoard`, before `boardJobs`.
///
/// # Errors
/// The desks could not be resolved, or the read failed. The page must fail then, too: it keeps its last render.
pub async fn teaching_jobs(
    db: &Db,
    edition: &EditionScope,
    memo: Option<&RequestMemo>,
    now: DbTime,
) -> Result<TeachingBoard, ScopeError> {
    let scope = edition.scoped_listing(memo, false).await?;
    let (only, never) = scope
        .seller
        .map_or((None, None), |SellerFilter { r#in, not_in }| (r#in, not_in));
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT l.id, l.title, l.city, l.attributes, l.price, l."priceUnit", l.currency,
                  coalesce(l."affiliateUrl", '') <> '' AS linked, s.name AS "sellerName", count(*) OVER () AS live
           FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" JOIN "Seller" s ON s.id = l."sellerId"
           WHERE l.verified AND l.status = 'active' AND c.slug = $1 AND l."subcategorySlug" = $2 AND l."listingType" = $3
             AND ($4::text[] IS NULL OR l."sellerId" = ANY($4)) AND ($5::text[] IS NULL OR l."sellerId" <> ALL($5))
             AND ($6::text IS NULL OR l."categoryId" <> $6)
           ORDER BY l."postedAt" DESC, l.id LIMIT $7"#,
    )
    .bind(LANDING_TARGET.category_slug)
    .bind(LANDING_TARGET.subcategory_slug)
    .bind(LANDING_TARGET.listing_type)
    .bind(only)
    .bind(never)
    .bind(scope.category_not)
    .bind(BOARD_MAX)
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    Ok(TeachingBoard {
        day: vn_today(now.millis()),
        live: rows.first().map_or(0, |row| row.live),
        jobs: rows.into_iter().map(TeachingJob::from).collect(),
    })
}

impl From<Row> for TeachingJob {
    fn from(row: Row) -> Self {
        Self {
            attributes: shown_attributes(row.attributes.as_deref()),
            id: row.id,
            title: row.title,
            city: row.city,
            price: float15(row.price),
            price_unit: row.price_unit,
            currency: row.currency,
            linked: row.linked,
            seller: JobSeller {
                name: row.seller_name,
            },
        }
    }
}

/// None of a text that is not JSON, or no object: `board.ts` reads it as `{}` too.
fn shown_attributes(stored: Option<&str>) -> Map<String, Value> {
    let stored = stored.and_then(|text| js_compat::json::parse(text).ok());
    let shown = |key: &str| {
        let value = stored.as_ref()?.get(key).filter(|v| v.is_string())?;
        Some((key.to_owned(), value.clone()))
    };
    ATTRIBUTES.into_iter().filter_map(shown).collect()
}

#[cfg(test)]
#[path = "jobs_vietnam_expats_teaching_board_tests.rs"]
mod tests;
