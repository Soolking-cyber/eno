//! `src/lib/brand-icons.ts`; unit `shared:lib#6`, note `shared-lib-6.md`.
//!
//! The logos of the npm package `simple-icons`. A brand that has none is drawn as its first letter.
//!
//! ⚠️ `contract/brand-icons.json` holds the slugs and titles only. The drawings are 4.7 MB: where they are kept is not decided, so
//! [`icon_path_for_slug`] has no body yet. Its finished form is in the job's folder, with its recording.

#![warn(unused, clippy::all)]
#![allow(clippy::todo)]

use std::{borrow::Cow, collections::HashMap, sync::LazyLock};

use js_compat::text::trim;

use crate::brand_normalize::normalize_brand;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrandIcon {
    pub slug: &'static str,
    pub title: &'static str,
}

/// Slug and title of each logo, in the order of the package's names. The file is compiled in and a test reads it, so the empty
/// table is never served.
static ICONS: LazyLock<Vec<(&'static str, String)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/brand-icons.json")).unwrap_or_else(
        |error| {
            tracing::error!(%error, "brand-icons.json");
            Vec::new()
        },
    )
});

/// By slug and by title. ⚠️ Where two logos share a key the later one wins, as in TypeScript: `c` is C++.
static BY_KEY: LazyLock<HashMap<String, BrandIcon>> = LazyLock::new(|| {
    let mut icons = HashMap::new();
    for (slug, title) in ICONS.iter() {
        let icon = BrandIcon { slug, title };
        icons.insert((*slug).to_owned(), icon);
        icons.insert(normalize_brand(title), icon);
    }
    icons
});

/// The logo for a key of `normalize_brand`.
#[must_use]
pub fn icon_for_brand(normalized: &str) -> Option<BrandIcon> {
    if normalized.is_empty() {
        return None;
    }
    BY_KEY.get(normalized).copied()
}

/// The path of a 24 by 24 drawing, for a stored `iconSlug`.
#[must_use]
pub fn icon_path_for_slug(slug: Option<&str>) -> Option<&'static str> {
    let _slug = slug?;
    todo!()
}

/// What a brand is drawn with: the logo an admin chose, otherwise the one of its slug.
#[must_use]
pub fn brand_icon_path<'a>(
    logo_path: Option<&'a str>,
    icon_slug: Option<&str>,
) -> Option<Cow<'a, str>> {
    let own = logo_path.map(trim).filter(|path| !path.is_empty());
    own.or_else(|| icon_path_for_slug(icon_slug))
        .map(Cow::Borrowed)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answers_as_typescript() {
        let recorded = include_str!("../tests/fixtures/shared-lib-6-icons.jsonl");
        let mut n = 0;
        for line in recorded.lines() {
            let line: serde_json::Value = serde_json::from_str(line).unwrap();
            // The cases of `path` wait for the drawings.
            if line[0] == "path" {
                continue;
            }
            let icon = icon_for_brand(line[1].as_str().unwrap());
            let icon = icon.map(|icon| [icon.slug, icon.title]);
            assert_eq!(json!(icon), line[2][0], "{line}");
            n += 1;
        }
        assert!(n >= 400, "{n}");
        assert!(ICONS.len() > 3000);
    }
}
