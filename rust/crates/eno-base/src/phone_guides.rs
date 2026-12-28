//! `src/lib/phone-guides.ts`; unit `shared:lib#39`, note `shared-lib-39.md`.
//!
//! The buying guides for phones, each written twice: one in English, one in Vietnamese, two articles about one subject. The list is
//! exported from the TypeScript to `rust/contract/phone-guides.json`.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;
use serde::Serialize;

use crate::guides_registry::Lang;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhoneGuide {
    /// Its address at the top of the site.
    pub slug: String,
    pub published: String,
    /// The last edit a reader would notice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
    /// `en` or `vi`: the language it is written in.
    pub lang: String,
    /// The guide on the same subject in the other language. It names this one.
    pub pair: String,
    pub label: String,
    pub blurb: String,
    /// See [`phone_guide_categories`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub categories: Option<Vec<String>>,
}

fn read() -> serde_json::Result<Vec<PhoneGuide>> {
    serde_json::from_str(include_str!("../../../contract/phone-guides.json"))
}

/// Each topic as its English guide, then its Vietnamese one. The file is compiled in and a test reads it, so the empty list is never served.
pub static PHONE_GUIDES: LazyLock<Vec<PhoneGuide>> = LazyLock::new(|| {
    read().unwrap_or_else(|error| {
        tracing::error!(%error, "phone-guides.json");
        Vec::new()
    })
});

/// The part of the guides page that lists them: `#phones`.
pub const PHONE_GUIDES_SECTION: &str = "phones";

/// `PHONE_GUIDE_PATHS`: the address of each guide, without the slash in front.
pub fn phone_guide_paths() -> impl Iterator<Item = &'static str> {
    PHONE_GUIDES.iter().map(|guide| guide.slug.as_str())
}

/// The guides in one language: an article links only those of its own.
#[must_use]
pub fn phone_guides_in(lang: Lang, except: Option<&str>) -> Vec<&'static PhoneGuide> {
    let code = match lang {
        Lang::En => "en",
        Lang::Vi => "vi",
    };
    PHONE_GUIDES
        .iter()
        .filter(|guide| guide.lang == code && Some(guide.slug.as_str()) != except)
        .collect()
}

/// The guide's twin in the other language.
#[must_use]
pub fn phone_guide_pair(slug: &str) -> Option<&'static PhoneGuide> {
    let by_slug = |slug: &str| PHONE_GUIDES.iter().find(|guide| guide.slug == slug);
    by_slug(&by_slug(slug)?.pair)
}

/// The category pages that link it, the first one first: electronics, unless the guide names others.
#[must_use]
pub fn phone_guide_categories(g: &PhoneGuide) -> Vec<&str> {
    g.categories.as_ref().map_or_else(
        || vec!["electronics"],
        |own| own.iter().map(String::as_str).collect(),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn every_guide_and_its_twin_name_each_other() {
        let guides = read().unwrap();
        assert!(guides.len() >= 36);
        for guide in &guides {
            let twin = phone_guide_pair(&guide.slug).unwrap();
            assert_eq!(twin.pair, guide.slug);
            assert_ne!(twin.lang, guide.lang);
            assert_eq!(twin.published, guide.published);
        }
    }

    #[test]
    fn answers_as_typescript() {
        let slugs =
            |guides: Vec<&PhoneGuide>| guides.iter().map(|g| g.slug.clone()).collect::<Vec<_>>();
        let mut count = 0;
        for line in include_str!("../tests/fixtures/shared-lib-39-guides.jsonl").lines() {
            let (op, arg, want): (String, Option<String>, Value) =
                serde_json::from_str(line).unwrap();
            let arg = arg.as_deref();
            let got = match op.as_str() {
                "in" => json!([
                    slugs(phone_guides_in(Lang::En, arg)),
                    slugs(phone_guides_in(Lang::Vi, arg))
                ]),
                "pair" => json!(phone_guide_pair(arg.unwrap()).map(|g| &g.slug)),
                "categories" => {
                    let guide = PHONE_GUIDES.iter().find(|g| g.slug == arg.unwrap());
                    json!(phone_guide_categories(guide.unwrap()))
                }
                "paths" => json!(phone_guide_paths().collect::<Vec<_>>()),
                "section" => json!(PHONE_GUIDES_SECTION),
                "all" => json!(*PHONE_GUIDES),
                _ => unreachable!(),
            };
            assert_eq!(got, want, "{op} {arg:?}");
            count += 1;
        }
        assert!(count > 85, "{count}");
    }
}
