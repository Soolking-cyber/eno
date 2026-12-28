//! `src/app/sitemaps/[file]/folder.ts`; unit `shared:app/sitemaps/[file]#1`, note `shared-app_sitemaps_file_-1.md`.
//!
//! One live language folder's pages (`/sitemaps/<folder>.xml`), and the copies in the folders Google may not index
//! (`/sitemaps/bing-folders.xml`, for Bing alone). Both are filters of `pages.xml`'s own entries.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::lang_pinned::{
    FolderLang, RenderLang, ViPilot, folder_indexed, folder_of, folder_path, folder_prefixed,
    has_folder_twin, live_folder_of, pinned_variant,
};
use eno_listings::sitemap::{site_origin, urlset_xml};
use indexmap::IndexMap;
use url::Url;

use crate::sitemaps_file_build::{SitemapError, bing_listing_entries};
use crate::sitemaps_pages_xml_build::{PagesSitemapDeps, RentIndexMode, build_pages_sitemap};

pub const BING_FOLDERS_FILE: &str = "bing-folders.xml";

/// `ko.xml`: the live folder it names (lower case only, as its URLs).
#[must_use]
pub fn folder_sitemap_file(file: &str, lists: &ViPilot) -> Option<FolderLang> {
    let seg = file.strip_suffix(".xml")?;
    live_folder_of(seg, lists).filter(|folder| folder_of(*folder) == seg)
}

/// The capture of the first `<loc>([^<]+)</loc>`, as an address.
fn loc_url(entry: &str) -> Option<Url> {
    let loc = entry.match_indices("<loc>").find_map(|(at, open)| {
        let rest = &entry[at + open.len()..];
        let end = rest.find('<')?;
        (end > 0 && rest[end..].starts_with("</loc>")).then(|| &rest[..end])
    })?;
    Url::parse(loc).ok()
}

/// The first whole match of `<lastmod>[^<]*</lastmod>`, or "".
fn lastmod(entry: &str) -> &str {
    const OPEN: &str = "<lastmod>";
    const CLOSE: &str = "</lastmod>";
    entry
        .match_indices(OPEN)
        .find_map(|(at, _)| {
            let end = at + OPEN.len() + entry[at + OPEN.len()..].find('<')?;
            entry[end..]
                .starts_with(CLOSE)
                .then(|| &entry[at..end + CLOSE.len()])
        })
        .unwrap_or("")
}

/// `URL.host`: the name, and the port when it is not the scheme's own.
fn host_of(url: &Url) -> (Option<&str>, Option<u16>) {
    (url.host_str().filter(|host| !host.is_empty()), url.port())
}

/// The entries, unchanged and in their order, whose `<loc>` is a page of this host rendered in the folder.
///
/// # Errors
/// `origin` is no address.
pub fn folder_sitemap_entries(
    entries: &[String],
    folder: FolderLang,
    origin: &str,
    lists: &ViPilot,
) -> Result<Vec<String>, url::ParseError> {
    let origin = Url::parse(origin)?;
    let seg = folder_of(folder);
    let kept = |entry: &str| {
        loc_url(entry).is_some_and(|url| {
            host_of(&url) == host_of(&origin)
                && pinned_variant(url.path(), lists).map(RenderLang::as_str) == Some(seg)
        })
    };
    Ok(entries.iter().filter(|e| kept(e)).cloned().collect())
}

/// The live folders Google may not index, in the order of the live folders.
#[must_use]
pub fn bing_only_folders(lists: &ViPilot) -> Vec<FolderLang> {
    lists
        .folders
        .iter()
        .copied()
        .filter(|l| !folder_indexed(*l, lists))
        .collect()
}

/// For each plain URL, its copy in every live folder Google may not index that has one, with the entry's lastmod.
///
/// # Errors
/// `origin` is no address.
pub fn bing_folder_entries(
    entries: &[String],
    origin: &str,
    lists: &ViPilot,
) -> Result<Vec<String>, url::ParseError> {
    let base = origin.trim_end_matches('/');
    let origin = Url::parse(base)?;
    let hidden = bing_only_folders(lists);
    // The first entry wins, in the order of the first insertion.
    let mut out: IndexMap<String, String> = IndexMap::new();
    for entry in entries {
        let Some(url) = loc_url(entry) else { continue };
        let path = url.path();
        // The plain URLs only: a `/vi…` twin or a folder copy is not a source of copies.
        if host_of(&url) != host_of(&origin)
            || path == "/vi"
            || path.starts_with("/vi/")
            || folder_prefixed(path, lists).is_some()
        {
            continue;
        }
        let lastmod = lastmod(entry);
        for l in &hidden {
            if !has_folder_twin(path, *l, lists) {
                continue;
            }
            let at = format!("{base}{}", folder_path(*l, path));
            out.entry(at)
                .or_insert_with_key(|at| format!("  <url><loc>{at}</loc>{lastmod}</url>\n"));
        }
    }
    Ok(out.into_values().collect())
}

/// `buildFolderSitemap`, with the site's lists.
///
/// # Errors
/// `pages.xml` cannot be built (an unknown rent snapshot included), or the site's address is none.
pub async fn build_folder_sitemap(
    deps: &PagesSitemapDeps<'_>,
    folder: FolderLang,
    lists: &ViPilot,
) -> Result<String, SitemapError> {
    let pages = build_pages_sitemap(deps, RentIndexMode::Require)
        .await
        .map_err(SitemapError::Pages)?;
    let origin = site_origin(&deps.cx.config);
    let kept = folder_sitemap_entries(&pages.entries, folder, &origin, lists)
        .map_err(SitemapError::Origin)?;
    Ok(urlset_xml(&kept, &format!("{}.xml", folder_of(folder))))
}

/// `buildBingFolderSitemap`, with the site's lists.
///
/// # Errors
/// As [`build_folder_sitemap`].
pub async fn build_bing_folder_sitemap(
    deps: &PagesSitemapDeps<'_>,
    lists: &ViPilot,
) -> Result<String, SitemapError> {
    let pages = build_pages_sitemap(deps, RentIndexMode::Require)
        .await
        .map_err(SitemapError::Pages)?;
    let origin = site_origin(&deps.cx.config);
    let mut kept =
        bing_folder_entries(&pages.entries, &origin, lists).map_err(SitemapError::Origin)?;
    kept.extend(bing_listing_entries(&deps.cx.db, deps.scope, &origin, lists).await?);
    Ok(urlset_xml(&kept, BING_FOLDERS_FILE))
}

#[cfg(test)]
#[path = "sitemaps_file_folder_tests.rs"]
mod tests;
