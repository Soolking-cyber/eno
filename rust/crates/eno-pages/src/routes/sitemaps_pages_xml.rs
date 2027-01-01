//! `src/app/sitemaps/pages.xml/route.ts`; unit `area:page-sitemaps#1`, note `area-page-sitemaps-1.md`.
//!
//! Nothing of the request is read.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::Router;
use eno_core::cx::Cx;
use eno_listings::sitemap::urlset_xml;

use crate::sitemaps_vi_xml_build::SitemapReads;

pub fn routes(reads: &Arc<SitemapReads>) -> Router<Cx> {
    reads.route(
        "/sitemaps/pages.xml",
        "Failed to generate sitemaps/pages.xml (the last good copy stays served):",
        |reads| async move { Ok(urlset_xml(&reads.pages().await?, "pages.xml")) },
    )
}
