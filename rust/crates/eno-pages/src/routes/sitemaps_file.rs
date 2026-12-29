//! `src/app/sitemaps/[file]/route.ts`; unit `shared:app/sitemaps/[file]#1`, note `shared-app_sitemaps_file_-1.md`.
//!
//! Here too is what stands in for Next's 24 h ISR, one copy for each file name: the copy is served however old, an old one
//! is rebuilt behind the answer, a failed rebuild leaves it in place, and a failure is never kept as an answer.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    time::Duration,
};

use axum::{
    Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{
    edition::Edition,
    lang_pinned::{FolderLang, ViPilot},
};
use eno_core::{cx::Cx, district_slug::DistrictDirectory, edition_scope::EditionScope};
use eno_db::DbTime;
use eno_guard::{bare_500, only_get};
use eno_listings::{
    hcmc_rent_index_load_rent_index::RentIndexLoader,
    model_pages::ModelPages,
    sitemap::{parse_listing_sitemap_file, sitemap_vi_lists, urlset_xml, xml_response},
};
use tokio::{sync::OwnedMutexGuard, time::Instant};

use crate::{
    sitemaps_file_build::{SitemapError, edition, listing_sitemap_entries},
    sitemaps_file_folder::{
        BING_FOLDERS_FILE, build_bing_folder_sitemap, build_folder_sitemap, folder_sitemap_file,
    },
    sitemaps_pages_xml_build::PagesSitemapDeps,
};

/// `revalidate`.
const REVALIDATE: Duration = Duration::from_secs(86_400);
/// After a failed rebuild Next keeps the old copy for at most this long before it tries again.
const RETRY: Duration = Duration::from_secs(30);

/// The file names that have an answer. Their number is bounded, and so is the number of kept copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Child {
    Bing,
    Folder(FolderLang),
    Listings(u32),
}

/// The order of the checks is the route's.
fn child(file: &str, lists: &ViPilot) -> Option<Child> {
    if file == BING_FOLDERS_FILE {
        return Some(Child::Bing);
    }
    if let Some(folder) = folder_sitemap_file(file, lists) {
        return Some(Child::Folder(folder));
    }
    let k = parse_listing_sitemap_file(file)?;
    u32::try_from(k).ok().map(Child::Listings)
}

#[derive(Default)]
struct Kept {
    xml: Option<Arc<str>>,
    /// From when a request starts a rebuild of the copy.
    due: Option<Instant>,
    failures: u64,
}

/// One file name.
#[derive(Default)]
struct Slot {
    kept: Mutex<Kept>,
    /// Held by the one build that runs.
    flight: Arc<tokio::sync::Mutex<()>>,
}

impl Slot {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The copy at once, however old; without one the request waits for a build. `None` is a failed build with no copy.
    async fn get<F, Fut>(self: &Arc<Self>, file: &str, build: F) -> Option<Arc<str>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<String, SitemapError>> + Send + 'static,
    {
        // Both are copied out, so that the lock is free again: `start` takes it.
        let (xml, due, failures) = {
            let kept = self.kept();
            (kept.xml.clone(), kept.due, kept.failures)
        };
        if let Some(xml) = xml {
            if due.is_none_or(|due| Instant::now() >= due)
                && let Ok(flight) = Arc::clone(&self.flight).try_lock_owned()
            {
                self.start(flight, file, build());
            }
            return Some(xml);
        }
        let flight = Arc::clone(&self.flight).lock_owned().await;
        {
            let kept = self.kept();
            // The build this request waited for has ended: its answer is this one's too.
            if kept.xml.is_some() || kept.failures != failures {
                return kept.xml.clone();
            }
        }
        // A task of its own: a visitor who leaves does not stop the build.
        self.start(flight, file, build()).await.ok().flatten()
    }

    fn start<Fut>(
        self: &Arc<Self>,
        flight: OwnedMutexGuard<()>,
        file: &str,
        build: Fut,
    ) -> tokio::task::JoinHandle<Option<Arc<str>>>
    where
        Fut: Future<Output = Result<String, SitemapError>> + Send + 'static,
    {
        let slot = Arc::clone(self);
        let file = file.to_owned();
        // Set before the build, so that one that panics is not started again by the next request.
        slot.kept().due = Some(Instant::now() + RETRY);
        tokio::spawn(async move {
            let _flight = flight;
            let built = build.await;
            let mut kept = slot.kept();
            match built {
                Ok(xml) => {
                    let xml: Arc<str> = xml.into();
                    kept.xml = Some(Arc::clone(&xml));
                    kept.due = Some(Instant::now() + REVALIDATE);
                    Some(xml)
                }
                Err(error) => {
                    tracing::error!(
                        %error,
                        "Failed to generate sitemaps/{file} (the last good copy stays served):"
                    );
                    kept.failures += 1;
                    kept.due = Some(Instant::now() + RETRY);
                    None
                }
            }
        })
    }
}

/// What `pages.xml` is built through, made once for the process.
struct Reads {
    cx: Cx,
    scope: EditionScope,
    rent_index: RentIndexLoader,
    model_pages: ModelPages,
    districts: DistrictDirectory,
}

impl Reads {
    fn new(cx: &Cx) -> Result<Self, SitemapError> {
        let scope = EditionScope::new(cx.db.clone(), &edition()?);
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

/// One of these for each process.
#[derive(Default)]
struct Children {
    slots: Mutex<HashMap<String, Arc<Slot>>>,
    reads: OnceLock<Arc<Reads>>,
}

impl Children {
    fn slot(&self, file: &str) -> Arc<Slot> {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(slots.entry(file.to_owned()).or_default())
    }

    fn reads(&self, cx: &Cx) -> Result<Arc<Reads>, SitemapError> {
        if let Some(reads) = self.reads.get() {
            return Ok(Arc::clone(reads));
        }
        let reads = Arc::new(Reads::new(cx)?);
        Ok(Arc::clone(self.reads.get_or_init(|| reads)))
    }
}

async fn build(
    children: Arc<Children>,
    cx: Cx,
    child: Child,
    file: String,
    lists: &'static ViPilot,
) -> Result<String, SitemapError> {
    match child {
        Child::Bing => build_bing_folder_sitemap(&children.reads(&cx)?.deps(), lists).await,
        Child::Folder(folder) => {
            build_folder_sitemap(&children.reads(&cx)?.deps(), folder, lists).await
        }
        Child::Listings(k) => Ok(urlset_xml(
            &listing_sitemap_entries(&cx, k, lists).await?,
            &file,
        )),
    }
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        [
            // The type of the blob that Next keeps a cached answer in.
            (header::CONTENT_TYPE, "text/plain;charset=utf-8"),
            // An answer that names no time of its own gets the route's `revalidate`, and a year less that day for the old copy.
            (
                header::CACHE_CONTROL,
                "s-maxage=86400, stale-while-revalidate=31449600",
            ),
        ],
        "Not Found",
    )
        .into_response()
}

async fn answer(children: Arc<Children>, cx: Cx, file: String, all: bool) -> Response {
    let edition = Edition::parse(cx.config.get("NEXT_PUBLIC_ENO_EDITION"));
    let lists = sitemap_vi_lists(edition.unwrap_or(Edition::Marketplace));
    let child = child(&file, lists).filter(|child| all || matches!(child, Child::Listings(_)));
    let Some(child) = child else {
        return not_found();
    };
    let slot = children.slot(&file);
    let name = file.clone();
    match slot
        .get(&file, move || build(children, cx, child, name, lists))
        .await
    {
        Some(xml) => xml_response(String::from(&*xml)),
        None => bare_500(),
    }
}

/// Nothing of the request but the file name is read. `pages.xml` and `vi.xml` are static routes, which win over this one.
pub fn routes() -> Router<Cx> {
    router(true)
}

/// The listing files alone: the others hold what the repository says, which changes with every published guide.
pub fn listing_files() -> Router<Cx> {
    router(false)
}

fn router(all: bool) -> Router<Cx> {
    let children = Arc::new(Children::default());
    Router::new().route(
        "/sitemaps/{file}",
        only_get(move |State(cx): State<Cx>, Path(file): Path<String>| {
            answer(Arc::clone(&children), cx, file, all)
        }),
    )
}

#[cfg(test)]
#[path = "sitemaps_file_tests.rs"]
mod tests;
