//! `src/app/sitemap.xml/route.ts`; unit `area:page-sitemap_xml#1`, note `area-page-sitemap_xml-1.md`.
//!
//! The document is [`crate::sitemap_xml_build`]'s. Next's 24 h ISR is the [`LastGood`] copy that `/sitemaps/pages.xml` uses.
//! Nothing of the request is read.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{Router, extract::State, response::Response};
use eno_core::{
    cx::{Cx, Error},
    district_slug::DistrictDirectory,
    edition_scope::EditionScope,
};
use eno_db::DbTime;
use eno_guard::{bare_500, only_get};
use eno_listings::{hcmc_rent_index_load_rent_index::RentIndexLoader, model_pages::ModelPages};

use super::schema_feed_jsonl::{Edition, edition};
use crate::{
    sitemap_xml_build::{RootSitemapError, build_root_sitemap},
    sitemaps_pages_xml_build::{PagesSitemapDeps, PagesSitemapError},
    sitemaps_vi_xml_build::LastGood,
};

/// What the builder reads through, made once for the process.
struct Reads {
    cx: Cx,
    scope: EditionScope,
    rent_index: RentIndexLoader,
    model_pages: ModelPages,
    districts: DistrictDirectory,
}

fn failure(message: String) -> PagesSitemapError {
    PagesSitemapError::Source(Error::Other(message))
}

/// The copy keeps the error of `pages.xml`, so the two others of the root are carried in it for the log.
fn logged(error: RootSitemapError) -> PagesSitemapError {
    match error {
        RootSitemapError::Pages(error) => error,
        other => failure(format!("{other:?}")),
    }
}

/// A copy of the document, not yet built.
fn root_copy(cx: &Cx, edition: Edition) -> Result<Arc<LastGood>, PagesSitemapError> {
    // Without the desks' settings there is no document: a wrong set is never served.
    let edition = edition.map_err(|error| failure(format!("sitemap.xml: {error:?}")))?;
    let scope = EditionScope::new(cx.db.clone(), &edition);
    let reads = Arc::new(Reads {
        cx: cx.clone(),
        rent_index: RentIndexLoader::new(cx.db.clone(), Arc::new(scope.clone())),
        model_pages: ModelPages::new(cx.db.clone(), scope.clone()),
        districts: DistrictDirectory::new(cx.db.clone(), scope.clone()),
        scope,
    });
    Ok(LastGood::new(
        "Failed to generate sitemap.xml (the last good copy stays served):",
        Box::new(move || {
            let reads = Arc::clone(&reads);
            Box::pin(async move {
                let deps = PagesSitemapDeps {
                    cx: &reads.cx,
                    scope: &reads.scope,
                    rent_index: &reads.rent_index,
                    model_pages: &reads.model_pages,
                    districts: &reads.districts,
                    now: DbTime::now(),
                };
                let built = build_root_sitemap(&deps).await.map_err(logged)?;
                Ok(built.xml)
            })
        }),
    ))
}

/// The process's copy; the first caller's [`Cx`] is the one it is built with.
fn shared(cx: &Cx) -> Result<&'static Arc<LastGood>, PagesSitemapError> {
    static COPY: OnceLock<Arc<LastGood>> = OnceLock::new();
    if let Some(copy) = COPY.get() {
        return Ok(copy);
    }
    let copy = root_copy(cx, edition())?;
    Ok(COPY.get_or_init(|| copy))
}

/// Builds the body. Called at start, before the slot takes traffic, as `next build` prerenders the route.
///
/// # Errors
/// There is no copy and the build failed. It is logged.
pub async fn fill_root_sitemap(cx: &Cx) -> Result<(), PagesSitemapError> {
    shared(cx)?.get().await.map(drop)
}

async fn get(State(cx): State<Cx>) -> Response {
    match shared(&cx) {
        Ok(copy) => copy.answer().await,
        Err(error) => {
            tracing::error!(%error, "Failed to generate sitemap.xml");
            bare_500()
        }
    }
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/sitemap.xml", only_get(get))
}

#[cfg(test)]
#[path = "sitemap_xml_tests.rs"]
mod tests;
