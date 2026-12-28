//! `src/lib/image-loader.ts`; unit `shared:lib#21`, note `shared-lib-21.md`.
//!
//! The address of a picture as Next's optimizer takes it. `OPTIMIZED_LOCAL_PATH` is read by TypeScript tests only.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::borrow::Cow;

use js_compat::url::encode_component;
use url::{Url, quirks};

use crate::listing_image::listing_image_source;

/// The one quality of the app; Next refuses a value that is not on its list.
const QUALITY: u32 = 60;
const FILE_TYPES: [&str; 8] = ["avif", "gif", "ico", "jpg", "jpeg", "png", "svg", "webp"];

/// ⚠️ Next has both baked in when it is built. The values here must be those of the build that serves `/_next/image`. Empty when not set.
#[derive(Clone, Debug, Default)]
pub struct Origins {
    /// `NEXT_PUBLIC_SUPABASE_URL`
    pub public: String,
    /// `NEXT_PUBLIC_IMAGE_INTERNAL_ORIGIN`: the same storage on the network of the containers.
    pub internal: String,
}

/// An address of our storage with the internal origin in place of the public one; everything else as it came.
#[must_use]
pub fn internalize<'a>(src: &'a str, origins: &Origins) -> Cow<'a, str> {
    let web = src.starts_with("http://") || src.starts_with("https://");
    let swapped = web.then(|| swap(src, origins)).flatten();
    swapped.map_or(Cow::Borrowed(src), Cow::Owned)
}

fn swap(src: &str, origins: &Origins) -> Option<String> {
    let mut url = Url::parse(&without_dots(src)).ok()?;
    let public = Url::parse(&origins.public).ok()?;
    // The whole origin: `https://sb.eno.vn.evil.test` begins with ours too.
    if quirks::origin(&url) != quirks::origin(&public) {
        return None;
    }
    let internal = Url::parse(&origins.internal).ok()?;
    // As the setters of JavaScript: one that refuses leaves its part, and a host without a port keeps the port that is there.
    let _ = quirks::set_protocol(&mut url, quirks::protocol(&internal));
    let _ = quirks::set_host(&mut url, quirks::host(&internal));
    Some(url.into())
}

/// An `http(s)://` address with the dot segments of its path taken out, as the URL standard does it. The `url` crate keeps a segment
/// such as `a:` before `..`, because it takes it for a Windows drive.
fn without_dots(src: &str) -> String {
    // As the parser: control characters and spaces at the end go, and tabs and line ends anywhere.
    let mut src = src.trim_end_matches(|c| c <= ' ').to_owned();
    src.retain(|c| !matches!(c, '\t' | '\n' | '\r'));
    let slash = ['/', '\\'];
    let after = src.split_once(':').map_or("", |(_, after)| after);
    let place = after.trim_start_matches(slash);
    let (place, rest) = place.split_at(place.find(['?', '#']).unwrap_or(place.len()));
    let Some((host, path)) = place.split_once(slash) else {
        return src;
    };
    let mut kept: Vec<&str> = Vec::new();
    let mut parts = path.split(slash).peekable();
    while let Some(part) = parts.next() {
        let dots = part.to_ascii_lowercase().replace("%2e", ".");
        if dots == ".." {
            kept.pop();
        }
        if !matches!(dots.as_str(), "." | "..") {
            kept.push(part);
        } else if parts.peek().is_none() {
            kept.push("");
        }
    }
    let scheme = src.split(':').next().unwrap_or_default();
    format!("{scheme}://{host}/{}{rest}", kept.join("/"))
}

/// A picture file of our own, which the optimizer must not read: `/`, plain folders that do not begin with a dot, a picture's ending, and
/// nothing else. Not below `/api/`.
#[must_use]
pub fn served_as_is(src: &str) -> bool {
    let Some(path) = src.strip_prefix('/') else {
        return false;
    };
    let plain = |part: &str| {
        !part.starts_with(['.', '-'])
            && !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    let mut parts = path.split('/');
    let file = parts.next_back().unwrap_or_default();
    let in_api = path
        .split_once('/')
        .is_some_and(|(first, _)| first.eq_ignore_ascii_case("api"));
    let picture = file.rsplit_once('.').is_some_and(|(name, ending)| {
        plain(name) && FILE_TYPES.iter().any(|t| ending.eq_ignore_ascii_case(t))
    });
    !in_api && picture && parts.all(plain)
}

/// `enoImageLoader`: a file of our own as it is; a listing photo through `/listing-images`; anything else with the internal origin.
#[must_use]
pub fn image_loader_url(src: &str, width: u32, quality: Option<u32>, origins: &Origins) -> String {
    loader_url_with(src, width, quality, origins, listing_image_source)
}

fn loader_url_with(
    src: &str,
    width: u32,
    quality: Option<u32>,
    origins: &Origins,
    listing_source: impl Fn(&str, &str) -> String,
) -> String {
    if served_as_is(src) {
        return src.to_owned();
    }
    let local = listing_source(src, &origins.public);
    let url = if local == src {
        internalize(src, origins)
    } else {
        Cow::Owned(local)
    };
    let quality = quality.unwrap_or(QUALITY);
    format!(
        "/_next/image?url={}&w={width}&q={quality}",
        encode_component(&url)
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Case {
        origins: usize,
        src: String,
        internalized: String,
        as_is: bool,
        /// What `listingImageSource` answered (`shared:lib#26`).
        source: String,
        w: u32,
        q: Option<u32>,
        loaded: String,
    }

    fn each(mut check: impl FnMut(&Case, &Origins)) {
        let fixtures = [
            (
                include_str!("../tests/fixtures/shared-lib-21-loader.jsonl"),
                "ENO_SL21_LOADER",
            ),
            (
                include_str!("../tests/fixtures/shared-lib-21-loader-dots.jsonl"),
                "ENO_SL21_LOADER_DOTS",
            ),
        ];
        let mut n = 0;
        for (fixture, full) in fixtures {
            let more = std::env::var(full).map(|path| std::fs::read_to_string(path).unwrap());
            let mut lines = fixture.lines();
            let origins: Vec<(String, String)> =
                serde_json::from_str(lines.next().unwrap()).unwrap();
            for line in lines.chain(more.iter().flat_map(|m| m.lines())) {
                let case: Case = serde_json::from_str(line).unwrap();
                let (public, internal) = origins[case.origins].clone();
                check(&case, &Origins { public, internal });
                n += 1;
            }
        }
        assert!(n > 400, "{n}");
    }

    #[test]
    fn as_the_typescript() {
        each(|case, origins| {
            let src = case.src.as_str();
            assert_eq!(
                internalize(src, origins),
                case.internalized,
                "{src} {origins:?}"
            );
            assert_eq!(served_as_is(src), case.as_is, "{src}");
            let source = |asked: &str, host: &str| {
                assert_eq!((asked, host), (src, origins.public.as_str()));
                case.source.clone()
            };
            let got = loader_url_with(src, case.w, case.q, origins, source);
            assert_eq!(got, case.loaded, "{src} {origins:?}");
        });
    }

    #[test]
    fn with_the_real_listing_source() {
        each(|case, origins| {
            let got = image_loader_url(&case.src, case.w, case.q, origins);
            assert_eq!(got, case.loaded, "{} {origins:?}", case.src);
        });
    }
}
