//! `src/app/sitemap.xml/build.ts`; unit `shared:app/sitemap.xml#1`, note `shared-app_sitemap_xml-1.md`.
//!
//! The children of the sitemap index, and `/sitemap.xml` itself: one flat `<urlset>` while the site is small, the index once it
//! is not. The addresses, the bytes of both forms and the predicate of the count belong to `lib/sitemap.ts`.

use crate::sitemaps_file_build::{SitemapError, listing_entries};
use crate::sitemaps_pages_xml_build::PagesSitemapError;
use eno_base::lang_pinned::VI_PILOT;
use eno_core::cx::Cx;
use eno_core::edition_scope::{EditionScope, ScopeError};
use eno_db::{
    Db, DbError,
    sqlx::{Postgres, QueryBuilder},
};
use eno_listings::sitemap::{
    self, listing_sitemap_count, listing_sitemap_path, submitted_listing_filter, urlset_xml,
};

pub const LISTINGS_PER_SITEMAP: u64 = sitemap::LISTINGS_PER_SITEMAP.unsigned_abs();

pub const MAX_URLS_PER_SITEMAP: u64 = sitemap::MAX_URLS_PER_SITEMAP.unsigned_abs();

/// How many listing children are read to see whether everything fits in one flat file.
const FLAT_CHILDREN: u64 = 3;

#[derive(Clone, Debug)]
pub struct IndexChildren {
    pub submitted: u64,
    pub locs: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootForm {
    Urlset,
    Index,
}

#[derive(Clone, Debug)]
pub struct RootSitemap {
    pub form: RootForm,
    pub xml: String,
}

/// Every one of them is a failed build: the route must answer none of them with a body it would keep.
#[derive(Debug)]
pub enum RootSitemapError {
    /// The count of the submitted listings.
    Count(ScopeError),
    /// The pages child, an unknown rent snapshot included.
    Pages(PagesSitemapError),
    /// A listing child.
    Listings(SitemapError),
}

/// # Errors
/// The desks cannot be resolved, or a read fails.
pub async fn sitemap_index_children(
    ctx: &Cx,
    scope: &EditionScope,
) -> Result<IndexChildren, ScopeError> {
    let filter = submitted_listing_filter(&ctx.db, scope).await?;
    let submitted = count_submitted(&ctx.db, |sql| filter.push_sql(sql)).await?;
    Ok(children(&sitemap::site_origin(&ctx.config), submitted))
}

async fn count_submitted(
    db: &Db,
    condition: impl FnOnce(&mut QueryBuilder<Postgres>),
) -> Result<u64, DbError> {
    let mut sql = QueryBuilder::new(r#"SELECT count(*) FROM "Listing" l WHERE "#);
    condition(&mut sql);
    let n: i64 = sql.build_query_scalar().fetch_one(db).await?;
    // A count is never under zero.
    Ok(n.unsigned_abs())
}

fn children(host: &str, submitted: u64) -> IndexChildren {
    // `PAGES_SITEMAP_PATH`
    let mut locs = vec![format!("{host}/sitemaps/pages.xml")];
    locs.extend(
        (0..listing_sitemap_count(submitted)).map(|k| format!("{host}{}", listing_sitemap_path(k))),
    );
    IndexChildren { submitted, locs }
}

/// `buildRootSitemap`. `pages` gives the entries of `pages.xml`, built in its `'require'` mode.
///
/// # Errors
/// The count, `pages` or a listing slice fails.
pub async fn build_root_sitemap(
    cx: &Cx,
    scope: &EditionScope,
    pages: impl Future<Output = Result<Vec<String>, PagesSitemapError>>,
) -> Result<RootSitemap, RootSitemapError> {
    let children = sitemap_index_children(cx, scope)
        .await
        .map_err(RootSitemapError::Count)?;
    let submitted = children.submitted;
    let pages = async { pages.await.map_err(RootSitemapError::Pages) };
    let host = sitemap::site_origin(&cx.config);
    let listings = async {
        let mut entries = Vec::new();
        for k in 0..listing_sitemap_count(submitted) {
            let k = u32::try_from(k).unwrap_or(u32::MAX);
            let slice = listing_entries(&cx.db, scope, &host, k, &VI_PILOT).await;
            entries.extend(slice.map_err(RootSitemapError::Listings)?);
        }
        Ok(entries)
    };
    root(children, pages, listings).await
}

/// Neither future is polled when the count already asks for the index.
async fn root<E>(
    children: IndexChildren,
    pages: impl Future<Output = Result<Vec<String>, E>>,
    listings: impl Future<Output = Result<Vec<String>, E>>,
) -> Result<RootSitemap, E> {
    if children.submitted <= FLAT_CHILDREN * LISTINGS_PER_SITEMAP {
        // Both at once; the first failure is the answer.
        let (mut entries, listings) = tokio::try_join!(pages, listings)?;
        entries.extend(listings);
        if u64::try_from(entries.len()).is_ok_and(|n| n <= MAX_URLS_PER_SITEMAP) {
            return Ok(RootSitemap {
                form: RootForm::Urlset,
                xml: urlset_xml(&entries, "sitemap.xml"),
            });
        }
    }
    Ok(RootSitemap {
        form: RootForm::Index,
        xml: sitemap::sitemap_index_xml(&children.locs),
    })
}

#[cfg(test)]
#[path = "sitemap_xml_build_tests.rs"]
mod tests;
