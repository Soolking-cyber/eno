//! `src/lib/all-listings.ts`; unit `gap-lib#1`, note `gap-lib-1.md`.
//!
//! `/all-listings`: every listing the sitemap submits, as plain links.
#![warn(unused, clippy::all, clippy::todo)]

use eno_core::edition_scope::{EditionScope, ScopeError};
use eno_db::{Db, float15};
use eno_listings::sitemap::submitted_listing_filter;
use serde::Serialize;
use sqlx::{Postgres, QueryBuilder, Row};

#[derive(Clone, Debug, Serialize)]
pub struct AllListingsPage {
    pub rows: Vec<AllListingsRow>,
    pub total: i64,
    pub pages: i64,
}

pub const ALL_LISTINGS_PER_PAGE: i64 = 200;

pub const ALL_LISTINGS_MAX_PAGES: i64 = 500;

/// `/all-listings/<n>` to n, for 2 to the maximum only: `^[1-9]\d{0,3}$`.
#[must_use]
pub fn parse_all_listings_page(raw: &str) -> Option<i64> {
    let digits = raw.bytes().all(|b| b.is_ascii_digit());
    if !digits || raw.len() > 4 || raw.starts_with('0') {
        return None;
    }
    let n: i64 = raw.parse().ok()?;
    (2..=ALL_LISTINGS_MAX_PAGES).contains(&n).then_some(n)
}

#[must_use]
pub fn all_listings_page_count(total: i64) -> i64 {
    total
        .saturating_add(ALL_LISTINGS_PER_PAGE - 1)
        .div_euclid(ALL_LISTINGS_PER_PAGE)
        .clamp(1, ALL_LISTINGS_MAX_PAGES)
}

#[must_use]
pub fn all_listings_href(page: i64) -> String {
    if page <= 1 {
        "/all-listings".to_owned()
    } else {
        format!("/all-listings/{page}")
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllListingsRow {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    /// Written with `js_compat::json::stringify`, which prints a whole double without `.0`.
    pub price: f64,
    pub currency: String,
    pub city: String,
}

/// The count and one page of the rows `filter` lets through, in id order. A page past the end still reads and finds nothing.
async fn page_of(
    db: &Db,
    filter: impl Fn(&mut QueryBuilder<Postgres>),
    page: i64,
) -> Result<AllListingsPage, sqlx::Error> {
    let mut count = QueryBuilder::<Postgres>::new(r#"SELECT COUNT(*) FROM "Listing" l WHERE "#);
    filter(&mut count);
    let mut list = QueryBuilder::<Postgres>::new(
        r#"SELECT l.id, l.title, l."titleVi", l.price, l.currency, l.city FROM "Listing" l WHERE "#,
    );
    filter(&mut list);
    list.push(" ORDER BY l.id ASC LIMIT ");
    list.push_bind(ALL_LISTINGS_PER_PAGE);
    list.push(" OFFSET ");
    list.push_bind(page.saturating_sub(1).saturating_mul(ALL_LISTINGS_PER_PAGE));

    let (total, rows) = tokio::try_join!(
        count.build_query_scalar::<i64>().fetch_one(db),
        list.build().fetch_all(db)
    )?;
    let rows = rows
        .iter()
        .map(|row| {
            Ok(AllListingsRow {
                id: row.try_get("id")?,
                title: row.try_get("title")?,
                title_vi: row.try_get("titleVi")?,
                price: float15(row.try_get("price")?),
                currency: row.try_get("currency")?,
                city: row.try_get("city")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    Ok(AllListingsPage {
        rows,
        total,
        pages: all_listings_page_count(total),
    })
}

/// `allListingsPage`.
///
/// # Errors
/// [`ScopeError`].
pub async fn all_listings_page(
    db: &Db,
    scope: &EditionScope,
    page: i64,
) -> Result<AllListingsPage, ScopeError> {
    let filter = submitted_listing_filter(db, scope).await?;
    Ok(page_of(db, |q| filter.push_sql(q), page)
        .await
        .map_err(eno_db::DbError::from)?)
}

#[cfg(test)]
#[path = "all_listings_tests.rs"]
mod tests;
