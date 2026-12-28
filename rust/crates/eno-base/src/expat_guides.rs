//! `src/lib/expat-guides.ts`; unit `shared:lib#15`, note `shared-lib-15.md`.
//!
//! The guides with a page of their own at the top of the site. The list is exported from the TypeScript to
//! `rust/contract/marketplace-guides.json`. `EXPAT_GUIDES`, the two of eno.forum, has no page on eno.vn and is not here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;

use crate::guides_registry::{GuideDates, Lang};
use crate::markdown_copy::markdown_copy;
use crate::phone_guides::phone_guides_in;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpatGuide {
    pub slug: String,
    pub published: String,
    /// The last edit a reader would notice.
    pub updated: Option<String>,
    pub label: String,
    pub blurb: String,
    /// Two guides have none: they are English and have no twin.
    pub lang: Option<Lang>,
    /// The same guide in the other language.
    pub pair: Option<String>,
    /// The category pages that link it, the one it is written for first.
    #[serde(default)]
    pub categories: Vec<String>,
}

fn read() -> serde_json::Result<Vec<ExpatGuide>> {
    serde_json::from_str(include_str!("../../../contract/marketplace-guides.json"))
}

/// The file is compiled in and a test reads it, so the empty list is never served.
static GUIDES: LazyLock<Vec<ExpatGuide>> = LazyLock::new(|| {
    read().unwrap_or_else(|error| {
        tracing::error!(%error, "marketplace-guides.json");
        Vec::new()
    })
});

/// `MARKETPLACE_GUIDES`, in the order of every list. Their paths and slugs are read off it.
#[must_use]
pub fn marketplace_guides() -> &'static [ExpatGuide] {
    &GUIDES
}

fn guide(slug: &str) -> Option<&'static ExpatGuide> {
    marketplace_guides().iter().find(|g| g.slug == slug)
}

#[must_use]
pub fn expat_guide_path(slug: &str) -> String {
    format!("/{slug}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideAlternates {
    pub canonical: String,
    /// Only for a guide with a twin.
    pub languages: Option<GuideLanguages>,
    /// The page's copy as `text/markdown`.
    pub markdown: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideLanguages {
    pub en: String,
    pub vi_vn: String,
    /// The English one.
    pub x_default: String,
}

/// `marketplaceGuideAlternates`. Both twins must name their language, or one would point at a page that does not point back. A slug that is
/// no guide is answered like one without a twin.
#[must_use]
pub fn marketplace_guide_alternates(slug: &str) -> GuideAlternates {
    let this = guide(slug);
    let twin = this.and_then(|g| g.pair.as_deref()).and_then(guide);
    let languages = this.zip(twin).and_then(|(this, twin)| {
        let (en, vi) = match (this.lang?, twin.lang?) {
            (Lang::En, Lang::Vi) => (this, twin),
            (Lang::Vi, Lang::En) => (twin, this),
            _ => return None,
        };
        Some(GuideLanguages {
            en: expat_guide_path(&en.slug),
            vi_vn: expat_guide_path(&vi.slug),
            x_default: expat_guide_path(&en.slug),
        })
    });
    let canonical = expat_guide_path(slug);
    GuideAlternates {
        markdown: markdown_copy(&canonical),
        canonical,
        languages,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideLink {
    pub href: String,
    pub label: &'static str,
    pub blurb: &'static str,
}

/// `marketplaceGuidesExcept`: the other guides in this one's language; the English ones for no guide.
#[must_use]
pub fn marketplace_guides_except(slug: Option<&str>) -> Vec<GuideLink> {
    let lang_of = |g: &ExpatGuide| g.lang.unwrap_or(Lang::En);
    let lang = slug.and_then(guide).map_or(Lang::En, lang_of);
    marketplace_guides()
        .iter()
        .filter(|g| Some(g.slug.as_str()) != slug && lang_of(g) == lang)
        .map(|g| GuideLink {
            href: expat_guide_path(&g.slug),
            label: &g.label,
            blurb: &g.blurb,
        })
        .collect()
}

/// `guideDates` for these and the phone guides; None where the TypeScript throws. The library's guides have a function of the same name in
/// `guides_registry.rs`.
#[must_use]
pub fn guide_dates(slug: &str) -> Option<GuideDates> {
    if let Some(g) = guide(slug) {
        return Some(GuideDates {
            published: &g.published,
            updated: g.updated.as_deref(),
        });
    }
    let phone = [Lang::En, Lang::Vi]
        .into_iter()
        .flat_map(|lang| phone_guides_in(lang, None))
        .find(|g| g.slug == slug)?;
    Some(GuideDates {
        published: &phone.published,
        updated: phone.updated.as_deref(),
    })
}

/// The answers of the TypeScript for one function of this unit: `w/shared-lib-15/oracle/cases.ts` wrote them, `[op, args, answer]` a line.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) fn recorded<A, R>(op: &str) -> Vec<(A, R)>
where
    A: serde::de::DeserializeOwned,
    R: serde::de::DeserializeOwned,
{
    use serde_json::{Value, from_value};
    let cases: Vec<(A, R)> = include_str!("../tests/fixtures/shared-lib-15.jsonl")
        .lines()
        .map(|line| serde_json::from_str::<(String, Value, Value)>(line).unwrap())
        .filter(|(name, ..)| name == op)
        .map(|(_, args, answer)| (from_value(args).unwrap(), from_value(answer).unwrap()))
        .collect();
    assert!(!cases.is_empty(), "no case of {op}");
    cases
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn the_export_loads_and_every_twin_points_back() {
        let guides = read().unwrap();
        assert!(guides.len() >= 13);
        for g in &guides {
            assert!(g.updated.as_ref().is_none_or(|day| *day >= g.published));
            let Some(pair) = &g.pair else { continue };
            let twin = guide(pair).unwrap();
            assert_eq!(twin.pair.as_ref(), Some(&g.slug));
            let languages = marketplace_guide_alternates(&g.slug).languages;
            assert!(languages.is_some());
            assert_eq!(languages, marketplace_guide_alternates(pair).languages);
        }
    }

    #[test]
    fn alternates_as_in_typescript() {
        for (slug, answer) in recorded::<String, Value>("alternates") {
            let got = marketplace_guide_alternates(&slug);
            let mut json = json!({"canonical": got.canonical});
            if let Some(l) = got.languages {
                json["languages"] = json!({"en": l.en, "vi-VN": l.vi_vn, "x-default": l.x_default});
            }
            json["types"] = json!({"text/markdown": got.markdown});
            assert_eq!(json.to_string(), answer.to_string());
        }
    }

    #[test]
    fn links_as_in_typescript() {
        for (slug, answer) in recorded::<Option<String>, Vec<String>>("except") {
            let got = marketplace_guides_except(slug.as_deref());
            let got: Vec<_> = got.into_iter().map(|link| link.href).collect();
            assert_eq!(got, answer, "{slug:?}");
        }
        for ((), answer) in recorded::<(), Value>("links") {
            let got: Value = marketplace_guides_except(None)
                .into_iter()
                .map(|l| json!({"href": l.href, "label": l.label, "blurb": l.blurb}))
                .collect();
            assert_eq!(got, answer);
        }
        for (slug, answer) in recorded::<String, String>("path") {
            assert_eq!(expat_guide_path(&slug), answer);
        }
        for ((), answer) in recorded::<(), Vec<String>>("paths") {
            let got: Vec<_> = marketplace_guides()
                .iter()
                .map(|g| expat_guide_path(&g.slug))
                .collect();
            assert_eq!(got, answer);
        }
    }

    #[test]
    fn dates_as_in_typescript() {
        #[derive(Deserialize)]
        struct Dates {
            published: String,
            updated: Option<String>,
        }
        for (slug, answer) in recorded::<String, Option<Dates>>("dates") {
            let got = guide_dates(&slug).map(|d| (d.published, d.updated));
            let answer = answer
                .as_ref()
                .map(|d| (d.published.as_str(), d.updated.as_deref()));
            assert_eq!(got, answer, "{slug}");
        }
        // A guide of eno.forum: the TypeScript knows its dates, eno.vn has no such page.
        assert!(guide_dates("moving-to-vietnam").is_none());
    }
}
