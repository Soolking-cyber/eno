//! `src/app/sitemaps/vi.xml/route.ts`; unit `area:page-sitemaps#1`, note `area-page-sitemaps-1.md`.
//!
//! Nothing of the request is read.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::Router;
use eno_core::cx::Cx;

use crate::sitemaps_vi_xml_build::{SitemapReads, vi_document};

pub fn routes(reads: &Arc<SitemapReads>) -> Router<Cx> {
    reads.route(
        "/sitemaps/vi.xml",
        "Failed to generate sitemaps/vi.xml (the last good copy stays served):",
        |reads| async move { vi_document(&reads.pages().await?, &reads.origin()) },
    )
}
