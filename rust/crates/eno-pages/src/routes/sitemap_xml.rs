//! `src/app/sitemap.xml/route.ts`; unit `area:page-sitemap_xml#1`, note `area-page-sitemap_xml-1.md`.
//!
//! The document is [`crate::sitemap_xml_build`]'s. Nothing of the request is read.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::Router;
use eno_core::cx::{Cx, Error};

use crate::{
    sitemap_xml_build::{RootSitemapError, build_root_sitemap},
    sitemaps_pages_xml_build::PagesSitemapError,
    sitemaps_vi_xml_build::SitemapReads,
};

/// The copy keeps the error of `pages.xml`, so the two others of the root are carried in it for the log.
fn logged(error: RootSitemapError) -> PagesSitemapError {
    match error {
        RootSitemapError::Pages(error) => error,
        other => PagesSitemapError::Source(Error::Other(format!("{other:?}"))),
    }
}

pub fn routes(reads: &Arc<SitemapReads>) -> Router<Cx> {
    reads.route(
        "/sitemap.xml",
        "Failed to generate sitemap.xml (the last good copy stays served):",
        |reads| async move {
            let pages = async { reads.pages().await.map(|entries| entries.to_vec()) };
            let built = build_root_sitemap(&reads.cx, &reads.scope, pages).await;
            Ok(built.map_err(logged)?.xml)
        },
    )
}

#[cfg(test)]
#[path = "sitemap_xml_tests.rs"]
mod tests;
