//! `src/app/sitemaps/vi.xml/build.ts`; unit `area:page-sitemaps#1`, note `area-page-sitemaps-1.md`.
//!
//! `/sitemaps/vi.xml` is the Vietnamese pages of `/sitemaps/pages.xml`: a filter of its entries, never a list of its own.
//!
//! Here too are what all sitemaps are built through ([`SitemapReads`]) and what stands in for Next's 24 h ISR ([`LastGood`]): the
//! last good document is served, an old one is rebuilt behind the answer, a failed rebuild leaves it in place, and a failure is never
//! kept as an answer.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use axum::{
    Router,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::{
    edition::Edition,
    lang_pinned::{RenderLang, ViPilot, pinned_variant},
    lang_variant::LangVariant,
};
use eno_core::{
    cx::{Cx, Error},
    district_slug::DistrictDirectory,
    edition_scope::EditionScope,
};
use eno_db::DbTime;
use eno_guard::only_get;
use eno_listings::{
    hcmc_rent_index_load_rent_index::RentIndexLoader,
    model_pages::ModelPages,
    sitemap::{site_origin, sitemap_vi_lists, urlset_xml, xml_response},
};
use tokio::{
    sync::{OnceCell, OwnedMutexGuard},
    time::Instant,
};
use url::Url;

use crate::sitemaps_pages_xml_build::{
    PagesSitemapDeps, PagesSitemapError, RentIndexMode, build_pages_sitemap,
};

/// `revalidate` of both routes.
const SITEMAP_REVALIDATE_SECS: u64 = 86_400;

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
pub(crate) fn vi_document(entries: &[String], origin: &str) -> Result<String, PagesSitemapError> {
    // The server is the marketplace and no other edition.
    let lists = sitemap_vi_lists(Edition::Marketplace);
    let kept = vi_sitemap_entries(entries, origin, lists)
        .map_err(|error| failure(format!("vi.xml: the site's address: {error}")))?;
    Ok(urlset_xml(&kept, "vi.xml"))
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

/// How long the entries of one build serve the other files. As long as a crawler takes to fetch all of them: what is cut from entries this
/// old is then kept for [`SITEMAP_REVALIDATE_SECS`].
const PAGES_KEPT: Duration = Duration::from_secs(600);

/// A failure is its words: everybody who waited for the build logs it.
type Entries = Result<Arc<[String]>, String>;

struct Taken {
    started: Instant,
    entries: Arc<OnceCell<Entries>>,
}

/// The entries of `pages.xml`, which the root and every folder file are cut from.
#[derive(Default)]
struct PagesEntries {
    taken: Mutex<Option<Taken>>,
}

impl PagesEntries {
    fn taken(&self) -> MutexGuard<'_, Option<Taken>> {
        self.taken.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Those of a build that began at most [`PAGES_KEPT`] ago, or else of `build`. Callers at the same time share one build, and its failure;
    /// a failure is not kept.
    async fn get<F, Fut>(&self, build: F) -> Result<Arc<[String]>, PagesSitemapError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Vec<String>, PagesSitemapError>>,
    {
        let cell = {
            let mut taken = self.taken();
            match &*taken {
                Some(kept) if kept.started.elapsed() < PAGES_KEPT => Arc::clone(&kept.entries),
                _ => {
                    let entries = Arc::default();
                    *taken = Some(Taken {
                        started: Instant::now(),
                        entries: Arc::clone(&entries),
                    });
                    entries
                }
            }
        };
        let read = || async {
            let built = build().await;
            built.map(Arc::from).map_err(|error| error.to_string())
        };
        let entries = cell.get_or_init(read).await.clone();
        if entries.is_err() {
            let mut taken = self.taken();
            if taken
                .as_ref()
                .is_some_and(|kept| Arc::ptr_eq(&kept.entries, &cell))
            {
                *taken = None;
            }
        }
        entries.map_err(failure)
    }
}

/// What every sitemap is built through. ⛔ One for the process: the rent snapshot in it dates `/hcmc-rent-index` and picks the district
/// pages, as the one `unstable_cache` entry does for all of them in Next.
pub struct SitemapReads {
    pub(crate) cx: Cx,
    pub(crate) scope: EditionScope,
    rent_index: RentIndexLoader,
    model_pages: ModelPages,
    districts: DistrictDirectory,
    pages: PagesEntries,
    /// Held by the one document that is built now: somebody who asks for all files at once starts one build after the other.
    turn: tokio::sync::Mutex<()>,
}

impl SitemapReads {
    /// `cx` and `scope` ask the same share of the pool. A build asks at most two questions at once.
    #[must_use]
    pub fn new(cx: Cx, scope: EditionScope) -> Arc<Self> {
        Arc::new(Self {
            rent_index: RentIndexLoader::new(cx.db.clone(), Arc::new(scope.clone())),
            model_pages: ModelPages::new(cx.db.clone(), scope.clone()),
            districts: DistrictDirectory::new(cx.db.clone(), scope.clone()),
            pages: PagesEntries::default(),
            turn: tokio::sync::Mutex::default(),
            cx,
            scope,
        })
    }

    /// `siteOrigin()`.
    pub(crate) fn origin(&self) -> String {
        site_origin(&self.cx.config)
    }

    /// The entries of `pages.xml`, never without the rent snapshot.
    pub(crate) async fn pages(&self) -> Result<Arc<[String]>, PagesSitemapError> {
        let build = || async {
            let deps = PagesSitemapDeps {
                cx: &self.cx,
                scope: &self.scope,
                rent_index: &self.rent_index,
                model_pages: &self.model_pages,
                districts: &self.districts,
                now: DbTime::now(),
            };
            let built = build_pages_sitemap(&deps, RentIndexMode::Require).await;
            built.map(|pages| pages.entries)
        };
        self.pages.get(build).await
    }

    /// `build`, once no other document is being built.
    pub(crate) async fn in_turn<T>(&self, build: impl Future<Output = T>) -> T {
        let _turn = self.turn.lock().await;
        build.await
    }

    /// The route of one document, with the copy that it serves. `message` is what it logs when `build` fails.
    pub(crate) fn route<F, Fut>(
        self: &Arc<Self>,
        path: &str,
        message: &'static str,
        build: F,
    ) -> Router<Cx>
    where
        F: Fn(Arc<Self>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, PagesSitemapError>> + Send + 'static,
    {
        let reads = Arc::clone(self);
        let build: Build = Box::new(move || {
            let (reads, built) = (Arc::clone(&reads), build(Arc::clone(&reads)));
            Box::pin(async move { reads.in_turn(built).await })
        });
        let copy = LastGood::new(message, build);
        let get = move || {
            let copy = Arc::clone(&copy);
            async move { copy.answer().await }
        };
        Router::new().route(path, only_get(get))
    }
}

#[cfg(test)]
#[path = "sitemaps_vi_xml_build_tests.rs"]
mod tests;
