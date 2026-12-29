//! `src/app/api/cron/indexnow/collect.ts`; unit `area:cron-indexnow#1`, note `area-cron-indexnow-1.md`.
//!
//! The sitemaps, built in the process for the IndexNow job: from the database, never from a kept copy of a route. Any part
//! that cannot be read stops the whole run, because a diff against a sitemap that misses a part would ping it as removed.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt,
    future::Future,
    sync::{Arc, OnceLock},
};

use eno_base::{
    edition::{Edition, EditionConfig},
    lang_pinned::ViPilot,
};
use eno_core::{cx::Cx, district_slug::DistrictDirectory, edition_scope::EditionScope};
use eno_db::DbTime;
use eno_listings::{
    hcmc_rent_index_load_rent_index::RentIndexLoader,
    model_pages::ModelPages,
    sitemap::{PAGES_SITEMAP_PATH, parse_listing_sitemap_file, sitemap_vi_lists, urlset_xml},
};
use indexmap::IndexMap;
use serde::Serialize;
use url::Url;

use crate::{
    indexnow_diff::parse_urlset,
    sitemap_xml_build::sitemap_index_children,
    sitemaps_file_build::listing_sitemap_entries,
    sitemaps_file_folder::{BING_FOLDERS_FILE, bing_folder_entries, bing_only_folders},
    sitemaps_pages_xml_build::{
        PagesSitemap, PagesSitemapDeps, RentIndexMode, build_pages_sitemap,
    },
};

/// Why nothing is sent. Its text is the `detail` of the answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceError {
    pub message: String,
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SourceError {}

fn failed(message: impl Into<String>) -> SourceError {
    SourceError {
        message: message.into(),
    }
}

/// One child of the index: its path and how many `<loc>`s it held, before the host filter.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Child {
    pub path: String,
    pub locs: usize,
}

#[derive(Clone, Debug)]
pub struct Collected {
    /// Each URL and its lastmod, `""` without one, in the order first seen.
    pub urls: IndexMap<String, String>,
    pub frozen: Vec<String>,
    pub children: Vec<Child>,
}

/// The three reads the collector is made of. An error is the text the answer carries.
pub trait Sources: Send + Sync {
    /// The locs of the sitemap index.
    fn index(&self) -> impl Future<Output = Result<Vec<String>, String>> + Send;
    /// `pages.xml`, an unknown rent snapshot freezing the rent index's URLs.
    fn pages(&self) -> impl Future<Output = Result<PagesSitemap, String>> + Send;
    /// The `<url>` entries of `listings-<k>.xml`.
    fn listings(&self, k: u32) -> impl Future<Output = Result<Vec<String>, String>> + Send;
}

/// `collectSitemaps`. `origin` is the site's own (`siteOrigin()`).
///
/// # Errors
/// A read fails, or the index or a child is not what it has to be.
pub async fn collect_sitemaps<S: Sources>(
    sources: &S,
    origin: &str,
    lists: &ViPilot,
) -> Result<Collected, SourceError> {
    let child_locs = sources.index().await.map_err(failed)?;
    if child_locs.is_empty() {
        return Err(failed("the sitemap index names no child"));
    }

    let mut urls = IndexMap::new();
    let mut frozen = Vec::new();
    let mut children = Vec::new();
    let mut copies: Option<IndexMap<String, String>> = None;
    for loc in &child_locs {
        let Ok(url) = Url::parse(loc) else {
            return Err(failed(format!(
                "the sitemap index names an unparseable child: {loc}"
            )));
        };
        let path = url.path();
        let xml = if path == PAGES_SITEMAP_PATH {
            let built = sources.pages().await.map_err(failed)?;
            frozen.extend(built.frozen);
            if !bing_only_folders(lists).is_empty() {
                let entries = bing_folder_entries(&built.entries, origin, lists)
                    .map_err(|error| failed(format!("the site's address: {error}")))?;
                let found = parse_urlset(&entries.concat()).0;
                if found.is_empty() {
                    return Err(failed(format!(
                        "{BING_FOLDERS_FILE} lists no URL on https://eno.vn"
                    )));
                }
                copies = Some(found);
            }
            built.xml
        } else {
            let file = path.strip_prefix("/sitemaps/").unwrap_or_default();
            let k = parse_listing_sitemap_file(file).and_then(|k| u32::try_from(k).ok());
            let Some(k) = k else {
                return Err(failed(format!(
                    "the sitemap index names an unknown child: {path}"
                )));
            };
            urlset_xml(&sources.listings(k).await.map_err(failed)?, file)
        };
        let (found, raw_count) = parse_urlset(&xml);
        if raw_count == 0 {
            return Err(failed(format!("{path} lists no URL")));
        }
        // Each child has to hold a URL of https://eno.vn: one of other hosts only would read as all its URLs removed.
        if found.is_empty() {
            return Err(failed(format!("{path} lists no URL on https://eno.vn")));
        }
        urls.extend(found);
        children.push(Child {
            path: path.to_owned(),
            locs: raw_count,
        });
    }
    if let Some(copies) = copies {
        let locs = copies.len();
        // A URL the index lists keeps the index's lastmod.
        for (url, lastmod) in copies {
            urls.entry(url).or_insert(lastmod);
        }
        children.push(Child {
            path: format!("/sitemaps/{BING_FOLDERS_FILE}"),
            locs,
        });
    }
    Ok(Collected {
        urls,
        frozen,
        children,
    })
}

/// What `pages.xml` is built through, made at the first run and kept: the rent snapshot and the model pages are remembered.
struct Reads {
    scope: EditionScope,
    rent_index: RentIndexLoader,
    model_pages: ModelPages,
    districts: DistrictDirectory,
}

/// The reads of the site itself.
pub struct SiteSources {
    cx: Cx,
    reads: OnceLock<Reads>,
}

impl SiteSources {
    #[must_use]
    pub fn new(cx: Cx) -> Self {
        Self {
            cx,
            reads: OnceLock::new(),
        }
    }

    fn reads(&self) -> Result<&Reads, String> {
        if let Some(reads) = self.reads.get() {
            return Ok(reads);
        }
        let edition = EditionConfig::from_env(|name| self.cx.config.get(name).map(str::to_owned))
            .map_err(|error| format!("the sitemaps: {error}"))?;
        let db = &self.cx.db;
        let scope = EditionScope::new(db.clone(), &edition);
        Ok(self.reads.get_or_init(|| Reads {
            rent_index: RentIndexLoader::new(db.clone(), Arc::new(scope.clone())),
            model_pages: ModelPages::new(db.clone(), scope.clone()),
            districts: DistrictDirectory::new(db.clone(), scope.clone()),
            scope,
        }))
    }
}

impl Sources for SiteSources {
    async fn index(&self) -> Result<Vec<String>, String> {
        let scope = &self.reads()?.scope;
        sitemap_index_children(&self.cx, scope)
            .await
            .map(|children| children.locs)
            .map_err(|error| error.to_string())
    }

    async fn pages(&self) -> Result<PagesSitemap, String> {
        let reads = self.reads()?;
        let deps = PagesSitemapDeps {
            cx: &self.cx,
            scope: &reads.scope,
            rent_index: &reads.rent_index,
            model_pages: &reads.model_pages,
            districts: &reads.districts,
            now: DbTime::now(),
        };
        build_pages_sitemap(&deps, RentIndexMode::Optional)
            .await
            .map_err(|error| error.to_string())
    }

    async fn listings(&self, k: u32) -> Result<Vec<String>, String> {
        listing_sitemap_entries(&self.cx, k, sitemap_vi_lists(Edition::Marketplace))
            .await
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "cron_indexnow_collect_tests.rs"]
mod tests;
