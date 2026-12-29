//! `src/app/sitemaps/[file]/build.ts`; unit `shared:app/sitemaps/[file]#1`, note `shared-app_sitemaps_file_-1.md`.
//!
//! The `<url>` entries of the k-th slice of the submitted listings, paged by `id`, never by `updatedAt`: one for each language Google may
//! index that a listing has words in.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use eno_base::{
    edition::EditionConfig,
    lang_pinned::{ViPilot, folder_indexed, folder_path},
    teachers_constants::TEACHER_LISTING_TYPE,
};
use eno_core::{
    cx::Cx,
    edition_scope::{DeskResolutionError, EditionScope, ScopeError},
};
use eno_db::{
    Db, DbError, DbTime,
    sqlx::{FromRow, Postgres, QueryBuilder},
};
use eno_listings::{
    listing_langs::{
        ListingWords, SavedLang, listing_alternates, listing_folder_langs, serves_listing_langs,
    },
    sitemap::{LISTINGS_PER_SITEMAP, site_origin, submitted_listing_filter},
};
use indexmap::IndexSet;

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

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Submitted {
    #[sqlx(flatten)]
    words: ListingWords,
    listing_type: String,
    updated_at: DbTime,
}

impl Submitted {
    /// A teacher's page has one language.
    fn teacher(&self) -> bool {
        self.listing_type == TEACHER_LISTING_TYPE
    }

    /// Nothing is escaped.
    fn entry(&self, loc: &str) -> String {
        let updated_at = self.updated_at;
        format!("  <url><loc>{loc}</loc><lastmod>{updated_at}</lastmod></url>\n")
    }
}

/// The k-th slice of the submitted listings, by id. Past the last one: none.
async fn submitted_slice(
    db: &Db,
    scope: &EditionScope,
    k: u32,
) -> Result<Vec<Submitted>, SitemapError> {
    let filter = submitted_listing_filter(db, scope)
        .await
        .map_err(SitemapError::Scope)?;
    let mut sql: QueryBuilder<Postgres> = QueryBuilder::new(
        r#"SELECT l.id, l."updatedAt", l."listingType", l.title, l."titleVi", l.description, l."descriptionVi", l."createdAt", l."sellerId"
           FROM "Listing" l WHERE "#,
    );
    filter.push_sql(&mut sql);
    sql.push(" ORDER BY l.id ASC OFFSET ")
        .push_bind(i64::from(k) * LISTINGS_PER_SITEMAP)
        .push(" LIMIT ")
        .push_bind(LISTINGS_PER_SITEMAP);
    let rows = sql.build_query_as().fetch_all(db).await;
    rows.map_err(|error| SitemapError::Db(error.into()))
}

/// `listingSitemapEntries`. A `k` past the end is an empty list.
///
/// # Errors
/// The desks cannot be resolved, or a read fails.
pub async fn listing_sitemap_entries(
    st: &Cx,
    k: u32,
    lists: &ViPilot,
) -> Result<Vec<String>, SitemapError> {
    let scope = EditionScope::new(st.db.clone(), &edition()?);
    listing_entries(&st.db, &scope, &site_origin(&st.config), k, lists).await
}

pub(crate) async fn listing_entries(
    db: &Db,
    scope: &EditionScope,
    host: &str,
    k: u32,
    lists: &ViPilot,
) -> Result<Vec<String>, SitemapError> {
    let rows = submitted_slice(db, scope, k).await?;
    // Google's folders, and English for a listing written in Vietnamese.
    let mut served = Vec::new();
    if !lists.row_families.is_empty() {
        served.push(SavedLang::En);
        let folders = lists.folders.iter().copied();
        served.extend(
            folders
                .filter(|l| folder_indexed(*l, lists))
                .map(SavedLang::Folder),
        );
    }
    let of_many: Vec<&ListingWords> = rows
        .iter()
        .filter(|l| !l.teacher())
        .map(|l| &l.words)
        .collect();
    let langs = listing_folder_langs(db, &of_many, &served)
        .await
        .map_err(SitemapError::Db)?;
    let entries = |l: &Submitted| -> Vec<String> {
        let saved = langs
            .get(&l.words.id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let set = (!l.teacher())
            .then(|| listing_alternates(&l.words, saved, host, lists))
            .flatten();
        let locs: IndexSet<String> = match set {
            Some(set) => set.into_values().collect(),
            None => IndexSet::from([format!("{host}/listings/{}", l.words.id)]),
        };
        locs.iter().map(|loc| l.entry(loc)).collect()
    };
    Ok(rows.iter().flat_map(entries).collect())
}

/// `bingListingEntries`: the first slice's pages in the folders Google may not index, which no other sitemap names.
///
/// # Errors
/// As [`listing_sitemap_entries`].
pub async fn bing_listing_entries(
    db: &Db,
    scope: &EditionScope,
    host: &str,
    lists: &ViPilot,
) -> Result<Vec<String>, SitemapError> {
    let folders = lists.folders.iter().copied();
    let hidden: Vec<SavedLang> = folders
        .filter(|l| !folder_indexed(*l, lists))
        .map(SavedLang::Folder)
        .collect();
    if hidden.is_empty() {
        return Ok(Vec::new());
    }
    let mut rows = submitted_slice(db, scope, 0).await?;
    rows.retain(|l| !l.teacher() && serves_listing_langs(&l.words.id, lists));
    let words: Vec<&ListingWords> = rows.iter().map(|l| &l.words).collect();
    let langs = listing_folder_langs(db, &words, &hidden)
        .await
        .map_err(SitemapError::Db)?;
    let copies = rows.iter().flat_map(|l| {
        let path = format!("/listings/{}", l.words.id);
        let saved = langs.get(&l.words.id).into_iter().flatten();
        saved.filter_map(move |lang| match lang {
            SavedLang::Folder(folder) => {
                Some(l.entry(&format!("{host}{}", folder_path(*folder, &path))))
            }
            SavedLang::En => None,
        })
    });
    Ok(copies.collect())
}

#[cfg(test)]
#[path = "sitemaps_file_build_tests.rs"]
mod tests;
