//! `src/lib/sitemap.ts`; unit `shared:lib#54`, note `shared-lib-54.md`. The sitemap's one definition of a submitted
//! listing, and its XML.
//!
//! ⛔ `/sitemap.xml`, its listing children, `/all-listings`, the schema feed and Reach all ask
//! [`submitted_listing_filter`], so that the count and the pages cannot disagree.

#![warn(unused, clippy::all, clippy::todo)]

use std::{future::Future, sync::LazyLock};

use axum::{
    body::Body,
    http::{HeaderValue, header},
    response::Response,
};
use eno_base::{
    edition::Edition,
    lang_pinned::{VI_PILOT, ViPilot, alternate_set, folder_path, indexed_folder_twins},
    teachers_constants::TEACHER_LISTING_TYPE,
};
use eno_core::{
    cx::Config,
    edition_scope::{EditionScope, ListingScope, ScopeError},
};
use eno_db::{Db, DbError, sqlx};
use sqlx::{Postgres, QueryBuilder};

use crate::{
    duplicate_import::KEPT_IMPORTS_SQL, teachers_search_index::searchable_teacher_listing_ids,
};

pub use eno_base::thin_import::MIN_IMPORT_DESCRIPTION_CHARS;

/// The protocol allows 50,000 URLs in a file, and a listing has one for each language: English, Vietnamese and the folders.
pub const LISTINGS_PER_SITEMAP: i64 = 50_000 / (2 + 21);
pub const MAX_URLS_PER_SITEMAP: i64 = 50_000;
/// A bound, so that no crawler can ask for child 999999.
pub const MAX_LISTING_SITEMAPS: u64 = 200;
pub const PAGES_SITEMAP_PATH: &str = "/sitemaps/pages.xml";

/// `submittedListingWhere()`: verified and active, inside the edition's sellers, no link to another shop, a teacher only
/// while the search verdict lets it in, and no thin or repeated import.
#[derive(Clone, Debug)]
pub struct SubmittedFilter {
    scope: ListingScope,
    teachers: Vec<String>,
    kept_imports: Vec<String>,
}

impl SubmittedFilter {
    /// Writes the filter as one condition, with its binds, over `"Listing" l`. A caller narrows it with `AND`.
    pub fn push_sql(&self, sql: &mut QueryBuilder<Postgres>) {
        sql.push("(l.verified AND l.status = 'active'");
        if let Some(seller) = &self.scope.seller {
            if let Some(ids) = &seller.r#in {
                sql.push(r#" AND l."sellerId" = ANY("#)
                    .push_bind(ids.clone())
                    .push(")");
            }
            if let Some(ids) = &seller.not_in {
                sql.push(r#" AND l."sellerId" <> ALL("#)
                    .push_bind(ids.clone())
                    .push(")");
            }
        }
        if let Some(category) = &self.scope.category_not {
            sql.push(r#" AND l."categoryId" <> "#)
                .push_bind(category.clone());
        }
        sql.push(r#" AND l."affiliateUrl" IS NULL AND (l."listingType" <> "#)
            .push_bind(TEACHER_LISTING_TYPE)
            .push(" OR l.id = ANY(")
            .push_bind(self.teachers.clone())
            .push(r#")) AND (l."externalId" IS NULL OR l."externalId" LIKE 'fb:%' OR l.id = ANY("#)
            .push_bind(self.kept_imports.clone())
            .push(")))");
    }
}

/// The imports long enough, and no repeat of an older one.
async fn kept_imports(db: &Db) -> Result<Vec<String>, DbError> {
    // 200 fits.
    #[allow(clippy::cast_possible_wrap)]
    let at_least = MIN_IMPORT_DESCRIPTION_CHARS as i64;
    Ok(sqlx::query_scalar(KEPT_IMPORTS_SQL)
        .bind(at_least)
        .fetch_all(db)
        .await?)
}

/// The three reads side by side; the first failure ends them.
async fn filter_with(
    db: &Db,
    scope: &EditionScope,
    teachers: impl Future<Output = Result<Vec<String>, DbError>>,
) -> Result<SubmittedFilter, ScopeError> {
    let (scope, teachers, kept_imports) = tokio::try_join!(
        scope.scoped_listing(None, true),
        async { Ok::<_, ScopeError>(teachers.await?) },
        async { Ok::<_, ScopeError>(kept_imports(db).await?) },
    )?;
    Ok(SubmittedFilter {
        scope,
        teachers,
        kept_imports,
    })
}

/// Reads what the filter needs, afresh at each call.
///
/// # Errors
/// The desks cannot be resolved, or a read fails. Never widened.
pub async fn submitted_listing_filter(
    db: &Db,
    scope: &EditionScope,
) -> Result<SubmittedFilter, ScopeError> {
    filter_with(db, scope, searchable_teacher_listing_ids(db)).await
}

#[must_use]
pub fn site_origin(cfg: &Config) -> String {
    cfg.get("NEXT_PUBLIC_APP_URL")
        .unwrap_or("https://eno.vn")
        .to_owned()
}

/// How many `listings-<k>.xml` children `n` submitted listings need.
#[must_use]
pub fn listing_sitemap_count(n: u64) -> u64 {
    n.div_ceil(LISTINGS_PER_SITEMAP.unsigned_abs())
        .min(MAX_LISTING_SITEMAPS)
}

#[must_use]
pub fn listing_sitemap_path(k: u64) -> String {
    format!("/sitemaps/listings-{k}.xml")
}

/// `listings-<k>.xml` to k; None for anything else, `01` and a k past the bound included.
#[must_use]
pub fn parse_listing_sitemap_file(f: &str) -> Option<u64> {
    let k = f.strip_prefix("listings-")?.strip_suffix(".xml")?;
    let plain =
        k.len() <= 6 && k.bytes().all(|b| b.is_ascii_digit()) && (k == "0" || !k.starts_with('0'));
    let k: u64 = k.parse().ok().filter(|_| plain)?;
    (k < MAX_LISTING_SITEMAPS).then_some(k)
}

/// Nothing is escaped.
#[must_use]
pub fn sitemap_index_xml(locs: &[String]) -> String {
    let body: String = locs
        .iter()
        .map(|loc| format!("  <sitemap><loc>{loc}</loc></sitemap>\n"))
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<sitemapindex xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n{body}</sitemapindex>"
    )
}

/// Rendered `<url>` entries in a urlset. A file over the cap is rejected whole, so the tail is trimmed, and logged.
#[must_use]
pub fn urlset_xml(entries: &[String], label: &str) -> String {
    let max = usize::try_from(MAX_URLS_PER_SITEMAP).unwrap_or(usize::MAX);
    let mut kept = entries;
    if entries.len() > max {
        tracing::error!(
            "[sitemap] {label} has {} URLs — trimmed to {max}; split it into another child",
            entries.len()
        );
        kept = &entries[..max];
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">\n{}</urlset>",
        kept.concat()
    )
}

#[must_use]
pub fn xml_response(xml: String) -> Response {
    let mut response = Response::new(Body::from(xml));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, s-maxage=3600, stale-while-revalidate=600"),
    );
    response
}

/// eno.forum's: no twins.
static NO_TWINS: LazyLock<ViPilot> = LazyLock::new(|| ViPilot {
    live: Vec::new(),
    retired: Vec::new(),
    families: Vec::new(),
    retired_families: Vec::new(),
    row_families: Vec::new(),
    folders: Vec::new(),
    indexed_folders: Vec::new(),
    folder_missing: std::collections::HashMap::new(),
});

/// The lists the sitemap pairs by.
#[must_use]
pub fn sitemap_vi_lists(e: Edition) -> &'static ViPilot {
    match e {
        Edition::Marketplace => &VI_PILOT,
        Edition::Services => &NO_TWINS,
    }
}

/// One submitted page's `<url>` entries: one, or one for each language it is offered in, each with the whole set of
/// alternates. `origin` has no slash at its end; `lastmod` is the rendered element or "". ⛔ Only for a page the sitemap
/// already submits.
#[must_use]
pub fn lang_url_entries(origin: &str, path: &str, lastmod: &str, lists: &ViPilot) -> Vec<String> {
    let at = |p: &str| {
        if p == "/" {
            origin.to_owned()
        } else {
            format!("{origin}{p}")
        }
    };
    let Some(set) = alternate_set(path, at, lists) else {
        return vec![format!("  <url><loc>{}</loc>{lastmod}</url>\n", at(path))];
    };
    let links: String = set
        .iter()
        .map(|(hl, href)| {
            format!("<xhtml:link rel=\"alternate\" hreflang=\"{hl}\" href=\"{href}\"/>")
        })
        .collect();
    let mut seen: Vec<&str> = Vec::new();
    for (_, href) in &set {
        if !seen.contains(&href.as_str()) {
            seen.push(href);
        }
    }
    seen.iter()
        .map(|loc| format!("  <url><loc>{loc}</loc>{lastmod}{links}</url>\n"))
        .collect()
}

/// An English article's folder copies that Google may index.
#[must_use]
pub fn article_folder_entries(
    origin: &str,
    path: &str,
    lastmod: &str,
    lists: &ViPilot,
) -> Vec<String> {
    indexed_folder_twins(path, lists)
        .into_iter()
        .map(|l| {
            format!(
                "  <url><loc>{origin}{}</loc>{lastmod}</url>\n",
                folder_path(l, path)
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "sitemap_tests.rs"]
mod tests;
