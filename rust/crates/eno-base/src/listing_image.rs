//! `src/lib/listing-image.ts`; unit `shared:lib#26`, note `shared-lib-26.md`.
//!
//! Which addresses name a photo or a video in our own storage. ⛔ Only the one plain spelling counts: with a query, a fragment or an escape
//! an address could name another member's file and not look like it, and deleting the one account would delete the other's photo.
//!
//! `host` is the storage address of the settings (`NEXT_PUBLIC_SUPABASE_URL`), with or without slashes at its end; without one nothing is
//! ours.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::url::encode_component;
use serde_json::Value;

pub const RASTER_EXTENSIONS: [&str; 6] = ["webp", "jpg", "jpeg", "png", "avif", "gif"];
pub const VIDEO_EXTENSIONS: [&str; 3] = ["mp4", "webm", "mov"];

const LISTINGS: &str = "listings";
const LISTING_VIDEOS: &str = "listing-videos";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectKey {
    /// `listings` or `listing-videos`
    pub bucket: &'static str,
    pub key: String,
    pub url: String,
}

/// `STORAGE_HOST`: the address without slashes at its end, or none.
#[must_use]
pub fn storage_host(host: &str) -> Option<&str> {
    Some(host.trim_end_matches('/')).filter(|host| !host.is_empty())
}

/// A letter or digit, then letters, digits, `.`, `_` and `-`.
fn is_segment(segment: &str) -> bool {
    segment.starts_with(|c: char| c.is_ascii_alphanumeric())
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn is_key(key: &str, extensions: &[&str]) -> bool {
    let (folders, file) = match key.rsplit_once('/') {
        Some((folders, file)) => (Some(folders), file),
        None => (None, key),
    };
    folders.is_none_or(|folders| folders.split('/').all(is_segment))
        && file.rsplit_once('.').is_some_and(|(name, ending)| {
            is_segment(name) && extensions.iter().any(|e| ending.eq_ignore_ascii_case(e))
        })
}

fn canonical_key<'a>(
    url: &'a str,
    host: &str,
    bucket: &str,
    extensions: &[&str],
) -> Option<&'a str> {
    url.strip_prefix(storage_host(host)?)?
        .strip_prefix("/storage/v1/object/public/")?
        .strip_prefix(bucket)?
        .strip_prefix('/')
        .filter(|key| is_key(key, extensions))
}

/// The file a plain address of ours names. ⛔ Whatever deletes files must ask here.
#[must_use]
pub fn listing_object_key(url: &str, host: &str) -> Option<ObjectKey> {
    [
        (LISTINGS, &RASTER_EXTENSIONS[..]),
        (LISTING_VIDEOS, &VIDEO_EXTENSIONS[..]),
    ]
    .into_iter()
    .find_map(|(bucket, extensions)| {
        canonical_key(url, host, bucket, extensions).map(|key| ObjectKey {
            bucket,
            key: key.to_owned(),
            url: url.to_owned(),
        })
    })
}

/// Whether it is anywhere in our storage, plain or not. What is ours and has no [`listing_object_key`] must be reported, never skipped.
#[must_use]
pub fn is_first_party_storage_url(url: &Value, host: &str) -> bool {
    let rest = storage_host(host).and_then(|host| url.as_str()?.strip_prefix(host));
    rest.is_some_and(|rest| rest.starts_with("/storage/v1/"))
}

#[must_use]
pub fn is_listing_image_url(url: &Value, host: &str) -> bool {
    url.as_str()
        .is_some_and(|url| canonical_key(url, host, LISTINGS, &RASTER_EXTENSIONS).is_some())
}

#[must_use]
pub fn is_listing_video_url(url: &Value, host: &str) -> bool {
    url.as_str()
        .is_some_and(|url| canonical_key(url, host, LISTING_VIDEOS, &VIDEO_EXTENSIONS).is_some())
}

/// `isMockImageUrl`: the pictures of made-up listings.
#[must_use]
pub fn is_mock_image_url(url: &str) -> bool {
    url.contains("picsum.photos") || url.contains("loremflickr.com")
}

/// Where a page loads a listing photo from. Any other address stays as it is.
#[must_use]
pub fn listing_image_source(src: &str, host: &str) -> String {
    canonical_key(src, host, LISTINGS, &RASTER_EXTENSIONS).map_or_else(
        || src.to_owned(),
        |key| format!("/listing-images?key={}", encode_component(key)),
    )
}

#[cfg(test)]
#[path = "shared_lib_26_tests.rs"]
mod tests;
