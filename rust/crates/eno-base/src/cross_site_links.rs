//! `src/lib/cross-site-links.ts`; unit `shared:lib#8`, note `shared-lib-8.md`.
//!
//! The values are those of `cross-site-links.stub.ts`, which `next.config.ts` puts in its place on eno.vn: every link of the real module
//! would lead back to the site the reader is on.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrossSiteLink {
    pub key: &'static str,
    pub href: &'static str,
    pub label_en: &'static str,
    pub label_vi: &'static str,
    pub blurb_en: &'static str,
    pub blurb_vi: &'static str,
}

pub const CROSS_SITE_REL: &str = "noopener";
pub const MARKETPLACE_HOME: Option<CrossSiteLink> = None;
pub const MARKETPLACE_LINKS: &[CrossSiteLink] = &[];
