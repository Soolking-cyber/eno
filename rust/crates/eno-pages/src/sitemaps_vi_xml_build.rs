//! `src/app/sitemaps/vi.xml/build.ts`; unit `area:page-sitemaps#1`, note `area-page-sitemaps-1.md`.
//!
//! `/sitemaps/vi.xml` is the Vietnamese pages of `/sitemaps/pages.xml`: a filter of its entries, never a list of its own.
//!
//! Here too is what stands in for Next's 24 h ISR for both addresses ([`LastGood`]): the last good document is served, an old
//! one is rebuilt behind the answer, a failed rebuild leaves it in place, and a failure is never kept as an answer.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    time::Duration,
};

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::{
    edition::{Edition, EditionConfig},
    lang_pinned::{RenderLang, ViPilot, pinned_variant},
    lang_variant::LangVariant,
};
use eno_core::{
    cx::{Cx, Error},
    district_slug::DistrictDirectory,
    edition_scope::EditionScope,
};
use eno_db::DbTime;
use eno_listings::{
    hcmc_rent_index_load_rent_index::RentIndexLoader,
    model_pages::ModelPages,
    sitemap::{site_origin, sitemap_vi_lists, urlset_xml, xml_response},
};
use tokio::{sync::OwnedMutexGuard, time::Instant};
use url::Url;

use crate::sitemaps_pages_xml_build::{
    PagesSitemapDeps, PagesSitemapError, RentIndexMode, build_pages_sitemap,
};

/// `revalidate` of both routes.
pub const SITEMAP_REVALIDATE_SECS: u64 = 86_400;

/// After a failed rebuild Next keeps the old copy for at most this long before it tries again.
const RETRY_SECS: u64 = 30;

/// The capture of the first `<loc>([^<]+)</loc>`.
fn first_loc(entry: &str) -> Option<&str> {
    entry.match_indices("<loc>").find_map(|(at, open)| {
        let rest = &entry[at + open.len()..];
        let end = rest.find('<')?;
        (end > 0 && rest[end..].starts_with("</loc>")).then(|| &rest[..end])
    })
}

/// `URL.host`: the name, and the port when it is not the scheme's own.
fn host_of(url: &Url) -> (Option<&str>, Option<u16>) {
    (url.host_str().filter(|host| !host.is_empty()), url.port())
}

/// `viSitemapEntries`: the entries, unchanged and in their order, whose `<loc>` is a page of this host that every reader gets
/// in Vietnamese.
///
/// # Errors
/// `origin` is no address.
pub fn vi_sitemap_entries(
    entries: &[String],
    origin: &str,
    lists: &ViPilot,
) -> Result<Vec<String>, url::ParseError> {
    let origin = Url::parse(origin)?;
    let vietnamese = |entry: &str| {
        first_loc(entry)
            .and_then(|loc| Url::parse(loc).ok())
            .is_some_and(|url| {
                host_of(&url) == host_of(&origin)
                    && pinned_variant(url.path(), lists)
                        == Some(RenderLang::Variant(LangVariant::Vi))
            })
    };
    Ok(entries
        .iter()
        .filter(|entry| vietnamese(entry))
        .cloned()
        .collect())
}

/// The document of `vi.xml` from the entries of `pages.xml`.
fn vi_document(entries: &[String], origin: &str) -> Result<String, PagesSitemapError> {
    // The server is the marketplace and no other edition.
    let lists = sitemap_vi_lists(Edition::Marketplace);
    let kept = vi_sitemap_entries(entries, origin, lists)
        .map_err(|error| failure(format!("vi.xml: the site's address: {error}")))?;
    Ok(urlset_xml(&kept, "vi.xml"))
}

/// `buildViSitemap`: the whole builder again, in the `'require'` mode of `pages.xml`.
///
/// # Errors
/// As [`build_pages_sitemap`]; also a `NEXT_PUBLIC_APP_URL` that is no address.
pub async fn build_vi_sitemap(deps: &PagesSitemapDeps<'_>) -> Result<String, PagesSitemapError> {
    let pages = build_pages_sitemap(deps, RentIndexMode::Require).await?;
    vi_document(&pages.entries, &site_origin(&deps.cx.config))
}

fn failure(message: String) -> PagesSitemapError {
    PagesSitemapError::Source(Error::Other(message))
}

type Built = Pin<Box<dyn Future<Output = Result<String, PagesSitemapError>> + Send>>;
type Build = Box<dyn Fn() -> Built + Send + Sync>;

struct Kept {
    xml: Option<Arc<str>>,
    /// From when a request starts a rebuild.
    due: Instant,
    failures: u64,
}

/// The last good document of one address.
pub(crate) struct LastGood {
    /// What the route logs when a build fails.
    message: &'static str,
    build: Build,
    kept: Mutex<Kept>,
    /// Held by the one build that runs.
    flight: Arc<tokio::sync::Mutex<()>>,
}

impl LastGood {
    pub(crate) fn new(message: &'static str, build: Build) -> Arc<Self> {
        Arc::new(Self {
            message,
            build,
            kept: Mutex::new(Kept {
                xml: None,
                due: Instant::now(),
                failures: 0,
            }),
            flight: Arc::default(),
        })
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The copy, at once, however old; an old one is rebuilt behind the answer. Without a copy, the request waits for a build.
    ///
    /// # Errors
    /// There is no copy and the build failed.
    pub(crate) async fn get(self: &Arc<Self>) -> Result<Arc<str>, PagesSitemapError> {
        let failures = {
            let kept = self.kept();
            if let Some(xml) = &kept.xml {
                if Instant::now() >= kept.due
                    && let Ok(flight) = Arc::clone(&self.flight).try_lock_owned()
                {
                    tokio::spawn(Arc::clone(self).rebuild(flight));
                }
                return Ok(Arc::clone(xml));
            }
            kept.failures
        };
        let flight = Arc::clone(&self.flight).lock_owned().await;
        {
            let kept = self.kept();
            if let Some(xml) = &kept.xml {
                return Ok(Arc::clone(xml));
            }
            // The build this request waited for failed: its answer is this one's too.
            if kept.failures != failures {
                return Err(failure(format!("{} no copy", self.message)));
            }
        }
        // A task of its own: a visitor who leaves does not stop the build.
        tokio::spawn(Arc::clone(self).rebuild(flight))
            .await
            .unwrap_or_else(|error| Err(failure(format!("{} {error}", self.message))))
    }

    async fn rebuild(
        self: Arc<Self>,
        _flight: OwnedMutexGuard<()>,
    ) -> Result<Arc<str>, PagesSitemapError> {
        // Set before the build, so that one that panics is not started again by the next request.
        self.kept().due = Instant::now() + Duration::from_secs(RETRY_SECS);
        let built = (self.build)().await;
        let mut kept = self.kept();
        match built {
            Ok(xml) => {
                let xml: Arc<str> = xml.into();
                kept.xml = Some(Arc::clone(&xml));
                kept.due = Instant::now() + Duration::from_secs(SITEMAP_REVALIDATE_SECS);
                Ok(xml)
            }
            Err(error) => {
                tracing::error!(%error, "{}", self.message);
                kept.failures += 1;
                kept.due = Instant::now() + Duration::from_secs(RETRY_SECS);
                Err(error)
            }
        }
    }

    /// The `GET` of a route: the document, or without one a 500 that nothing keeps.
    pub(crate) async fn answer(self: &Arc<Self>) -> Response {
        match self.get().await {
            Ok(xml) => xml_response(String::from(&*xml)),
            Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response(),
        }
    }
}

/// What the builder reads through, made once for the process.
struct Reads {
    cx: Cx,
    scope: EditionScope,
    rent_index: RentIndexLoader,
    model_pages: ModelPages,
    districts: DistrictDirectory,
}

impl Reads {
    fn new(cx: &Cx) -> Result<Self, PagesSitemapError> {
        let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
            .map_err(|error| failure(format!("the sitemaps: {error}")))?;
        let scope = EditionScope::new(cx.db.clone(), &edition);
        Ok(Self {
            cx: cx.clone(),
            rent_index: RentIndexLoader::new(cx.db.clone(), Arc::new(scope.clone())),
            model_pages: ModelPages::new(cx.db.clone(), scope.clone()),
            districts: DistrictDirectory::new(cx.db.clone(), scope.clone()),
            scope,
        })
    }

    fn deps(&self) -> PagesSitemapDeps<'_> {
        PagesSitemapDeps {
            cx: &self.cx,
            scope: &self.scope,
            rent_index: &self.rent_index,
            model_pages: &self.model_pages,
            districts: &self.districts,
            now: DbTime::now(),
        }
    }
}

/// The two documents. Each has its own copy, as each route has its own ISR entry.
pub(crate) struct Sitemaps {
    pub(crate) pages: Arc<LastGood>,
    pub(crate) vi: Arc<LastGood>,
}

impl Sitemaps {
    fn new(reads: Reads) -> Self {
        let reads = Arc::new(reads);
        let of_pages = Arc::clone(&reads);
        Self {
            pages: LastGood::new(
                "Failed to generate sitemaps/pages.xml (the last good copy stays served):",
                Box::new(move || {
                    let reads = Arc::clone(&of_pages);
                    Box::pin(async move {
                        let built =
                            build_pages_sitemap(&reads.deps(), RentIndexMode::Require).await?;
                        Ok(built.xml)
                    })
                }),
            ),
            vi: LastGood::new(
                "Failed to generate sitemaps/vi.xml (the last good copy stays served):",
                Box::new(move || {
                    let reads = Arc::clone(&reads);
                    Box::pin(async move { build_vi_sitemap(&reads.deps()).await })
                }),
            ),
        }
    }

    /// The process's copies; the first caller's [`Cx`] is the one they are built with.
    pub(crate) fn of(cx: &Cx) -> Result<&'static Self, PagesSitemapError> {
        static SITEMAPS: OnceLock<Sitemaps> = OnceLock::new();
        if let Some(made) = SITEMAPS.get() {
            return Ok(made);
        }
        let reads = Reads::new(cx)?;
        Ok(SITEMAPS.get_or_init(|| Self::new(reads)))
    }

    /// One after the other; the second is tried although the first failed.
    async fn fill(&self) -> Result<(), PagesSitemapError> {
        let pages = self.pages.get().await;
        let vi = self.vi.get().await;
        pages.and(vi).map(drop)
    }
}

/// Builds both bodies. Called at start, before the slot takes traffic, and again after a failure.
///
/// # Errors
/// The first of the two that has no copy. It is logged.
pub async fn fill_sitemaps(s: &Cx) -> Result<(), PagesSitemapError> {
    Sitemaps::of(s)?.fill().await
}

#[cfg(test)]
#[path = "sitemaps_vi_xml_build_tests.rs"]
mod tests;
