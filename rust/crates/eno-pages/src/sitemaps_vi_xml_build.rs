//! `src/app/sitemaps/vi.xml/build.ts`; unit `area:page-sitemaps#1`, note `area-page-sitemaps-1.md`.

use crate::sitemaps_pages_xml_build::PagesSitemapError;
use eno_base::lang_pinned::ViPilot;
use eno_core::cx::Cx;

pub const SITEMAP_REVALIDATE_SECS: u64 = 86_400;

pub fn vi_sitemap_entries(
    entries: &[String],
    origin: &str,
    lists: &ViPilot,
) -> Result<Vec<String>, url::ParseError> {
    todo!()
}

pub async fn build_vi_sitemap(ctx: &Cx) -> Result<String, PagesSitemapError> {
    todo!()
}

/// Builds both bodies. Called at start, before the slot takes traffic.
pub async fn fill_sitemaps(s: &Cx) -> Result<(), PagesSitemapError> {
    todo!()
}
