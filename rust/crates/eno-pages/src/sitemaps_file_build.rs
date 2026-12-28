//! `src/app/sitemaps/[file]/build.ts`; unit `shared:app/sitemaps/[file]#1`, note `shared-app_sitemaps_file_-1.md`.
//!
//! The `<url>` entries of the k-th slice of the submitted listings, paged by `id`, never by `updatedAt`.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use eno_base::edition::EditionConfig;
use eno_core::{
    cx::Cx,
    edition_scope::{DeskResolutionError, EditionScope, ScopeError},
};
use eno_db::{
    Db, DbError, DbTime,
    sqlx::{Postgres, QueryBuilder},
};
use eno_listings::sitemap::{LISTINGS_PER_SITEMAP, site_origin, submitted_listing_filter};

use crate::sitemaps_pages_xml_build::PagesSitemapError;

/// Every one of them is a failed build: none is answered with a body that would be kept.
#[derive(Debug)]
pub enum SitemapError {
    /// The desks cannot be resolved, or a read of the filter fails.
    Scope(ScopeError),
    /// The read of the slice.
    Db(DbError),
    /// `pages.xml`, which the folder files are cut from.
    Pages(PagesSitemapError),
    /// `NEXT_PUBLIC_APP_URL` is no address.
    Origin(url::ParseError),
}

impl fmt::Display for SitemapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scope(error) => error.fmt(f),
            Self::Db(error) => error.fmt(f),
            Self::Pages(error) => error.fmt(f),
            Self::Origin(error) => write!(f, "the site's address: {error}"),
        }
    }
}

impl std::error::Error for SitemapError {}

/// The desks' settings, from the real environment and not from `Config`, which drops empty values: an empty
/// `HIDDEN_DESK_OWNER_EMAILS` must refuse, not fall back to the desk lists.
pub(crate) fn edition() -> Result<EditionConfig, SitemapError> {
    EditionConfig::from_env(|name| std::env::var(name).ok()).map_err(|detail| {
        SitemapError::Scope(ScopeError::Desk(DeskResolutionError {
            detail,
            action: "serve a marketplace listing query",
        }))
    })
}

/// `listingSitemapEntries`. A `k` past the end is an empty list.
///
/// # Errors
/// The desks cannot be resolved, or a read fails.
pub async fn listing_sitemap_entries(st: &Cx, k: u32) -> Result<Vec<String>, SitemapError> {
    let scope = EditionScope::new(st.db.clone(), &edition()?);
    listing_entries(&st.db, &scope, &site_origin(&st.config), k).await
}

async fn listing_entries(
    db: &Db,
    scope: &EditionScope,
    host: &str,
    k: u32,
) -> Result<Vec<String>, SitemapError> {
    let filter = submitted_listing_filter(db, scope)
        .await
        .map_err(SitemapError::Scope)?;
    let mut sql: QueryBuilder<Postgres> =
        QueryBuilder::new(r#"SELECT l.id, l."updatedAt" FROM "Listing" l WHERE "#);
    filter.push_sql(&mut sql);
    sql.push(" ORDER BY l.id ASC OFFSET ")
        .push_bind(i64::from(k) * LISTINGS_PER_SITEMAP)
        .push(" LIMIT ")
        .push_bind(LISTINGS_PER_SITEMAP);
    let rows: Vec<(String, DbTime)> = sql
        .build_query_as()
        .fetch_all(db)
        .await
        .map_err(|error| SitemapError::Db(error.into()))?;
    Ok(rows
        .iter()
        .map(|(id, updated_at)| entry(host, id, *updated_at))
        .collect())
}

/// Nothing is escaped.
fn entry(host: &str, id: &str, updated_at: DbTime) -> String {
    format!("  <url><loc>{host}/listings/{id}</loc><lastmod>{updated_at}</lastmod></url>\n")
}

#[cfg(test)]
#[path = "sitemaps_file_build_tests.rs"]
mod tests;
