//! `src/lib/retired-categories.ts`; unit `shared:lib#47`, note `shared-lib-47.md`.
//!
//! `retiredCategoryRedirects` stays in TypeScript: its one redirect reaches Rust in `contract/http.json`. A test compares the lists with
//! `contract/seats-and-shelves.json`.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::url::encode_component;

/// Shelves that no list of categories offers any more. Their pages and listings stay, and one can still post in them.
pub const RETIRED_NAV_CATEGORIES: [&str; 3] = ["pets", "books-stationery", "hobbies-sports"];

/// Every category no page links to: four that were measured empty, and the retired ones.
pub const UNLINKED_CATEGORIES: [&str; 7] = [
    "property",
    "moving-sale",
    "community-events",
    "sports",
    "pets",
    "books-stationery",
    "hobbies-sports",
];

#[must_use]
pub fn is_retired_nav_category(slug: Option<&str>) -> bool {
    slug.is_some_and(|slug| RETIRED_NAV_CATEGORIES.contains(&slug))
}

/// Where a link to a category leads: its page, or for a retired one the explorer filtered to it. The page's slug is not encoded.
#[must_use]
pub fn category_browse_path(slug: &str) -> String {
    if is_retired_nav_category(Some(slug)) {
        format!("/?category={}", encode_component(slug))
    } else {
        format!("/c/{slug}")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_are_those_of_the_contract() {
        let file = include_str!("../../../contract/seats-and-shelves.json");
        let file: serde_json::Value = serde_json::from_str(file).unwrap();
        let ours = serde_json::json!([RETIRED_NAV_CATEGORIES, UNLINKED_CATEGORIES]);
        assert_eq!(ours[0], file["retiredNavCategories"]);
        assert_eq!(ours[1], file["unlinkedCategories"]);
    }

    #[test]
    fn as_typescript() {
        let cases = include_str!("../tests/fixtures/shared-lib-47-shelves.json");
        let cases: Vec<(Option<String>, bool, Option<String>)> =
            serde_json::from_str(cases).unwrap();
        assert!(cases.len() > 15);
        for (slug, retired, path) in cases {
            assert_eq!(
                is_retired_nav_category(slug.as_deref()),
                retired,
                "{slug:?}"
            );
            assert_eq!(slug.as_deref().map(category_browse_path), path);
        }
    }
}
