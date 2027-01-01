//! `src/lib/guides/registry.ts`; unit `shared:lib/guides#1`, note `shared-lib_guides-1.md`.
//!
//! The list, the unlisted slugs and each guide's heading and description are not typed here: `rust/contract/guides.json` is
//! exported from the TypeScript, again after every guide carry.

use crate::teach_guides_registry::{is_released, release_date};
use serde::Deserialize;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    En,
    Vi,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GuideEntry {
    pub slug: &'static str,
    pub lang: Lang,
    pub published: &'static str,
    pub updated: Option<&'static str>,
    pub released: Option<&'static str>,
    pub reviewed: Option<&'static str>,
    pub reviewed_digest: Option<&'static str>,
    pub pair: Option<&'static str>,
}

/// A guide's own heading and description.
#[derive(Deserialize)]
struct Doc {
    h1: Option<String>,
    description: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, bound(deserialize = "'de: 'static"))]
struct Exported {
    base: Base,
    unlisted: Vec<String>,
    guides: Vec<GuideEntry>,
    /// `GUIDE_CONTENT`, as far as this file reads it.
    content: HashMap<String, Doc>,
}

#[derive(Default, Deserialize)]
struct Base {
    en: String,
    vi: String,
}

fn read() -> serde_json::Result<Exported> {
    serde_json::from_str(include_str!("../../../contract/guides.json"))
}

/// The file is compiled in and a test reads it, so the empty list is never served.
static EXPORTED: LazyLock<Exported> = LazyLock::new(|| {
    read().unwrap_or_else(|error| {
        tracing::error!(%error, "guides.json");
        Exported::default()
    })
});

/// `GUIDES`, in the order of the TypeScript file, which is the order of every list.
pub fn guides() -> &'static [GuideEntry] {
    &EXPORTED.guides
}

/// `GUIDE_BASE[lang]`. Two short words that `category-guides.ts` writes out as well; a test holds them to the export.
pub const fn guide_base(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "/guides",
        Lang::Vi => "/huong-dan",
    }
}

pub fn guide_path(slug: &str, lang: Lang) -> String {
    format!("{}/{slug}", guide_base(lang))
}

pub fn guide_entry(slug: &str) -> Option<&'static GuideEntry> {
    guides().iter().find(|e| e.slug == slug)
}

/// `guideLabel`: the guide's heading, or its slug when it has no text.
pub fn guide_label(slug: &str) -> &str {
    let h1 = EXPORTED.content.get(slug).and_then(|d| d.h1.as_deref());
    h1.unwrap_or(slug)
}

/// `guideBlurb`: the guide's description, or nothing. Like `guide_label`, the answer borrows from `slug`.
pub fn guide_blurb(slug: &str) -> &str {
    let description = EXPORTED
        .content
        .get(slug)
        .and_then(|d| d.description.as_deref());
    description.unwrap_or("")
}

/// `GUIDE_CONTENT` has this slug: what `liveGuides` passes to `is_guide_live`.
pub fn has_guide_content(slug: &str) -> bool {
    EXPORTED.content.contains_key(slug)
}

/// `isGuideLive`: reviewed, its day reached, and its text in the build.
pub fn is_guide_live(e: &GuideEntry, now_ms: i64, has_content: impl Fn(&str) -> bool) -> bool {
    is_released(e.published, e.reviewed, now_ms) && has_content(e.slug)
}

/// `isGuideListed`: not one of `UNLISTED_GUIDES`.
pub fn is_guide_listed(slug: &str) -> bool {
    !EXPORTED.unlisted.iter().any(|u| u == slug)
}

pub fn live_guides(now_ms: i64) -> Vec<&'static GuideEntry> {
    let shown =
        |e: &&GuideEntry| is_guide_live(e, now_ms, has_guide_content) && is_guide_listed(e.slug);
    guides().iter().filter(shown).collect()
}

#[derive(Clone, Debug)]
pub struct GuideDates {
    pub published: &'static str,
    pub updated: Option<&'static str>,
}

/// `guideDates`: the day it really went live, and a later edit if there was one.
pub fn guide_dates(e: &GuideEntry) -> GuideDates {
    let published = release_date(e.published, e.reviewed, e.released);
    GuideDates {
        published,
        updated: e.updated.filter(|updated| *updated > published),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Recorded from the TypeScript by `w/shared-lib_guides-1/oracle/registry.ts`.
    const CASES: &str = include_str!("../tests/fixtures/shared-lib_guides-1-registry.json");

    #[derive(Deserialize)]
    #[serde(bound(deserialize = "'de: 'static"))]
    struct Made {
        /// `[published, reviewed, released, updated]`
        entry: [Option<&'static str>; 4],
        dates: (&'static str, Option<&'static str>),
        /// Whether it is live at each of `at`.
        live: String,
    }

    #[derive(Deserialize)]
    #[serde(bound(deserialize = "'de: 'static"))]
    struct Cases {
        at: Vec<i64>,
        made: Vec<Made>,
    }

    #[derive(Deserialize)]
    struct Real {
        slug: String,
        path: String,
        label: String,
        blurb: String,
        listed: bool,
        dates: (String, Option<String>),
    }

    #[derive(Deserialize)]
    struct Recording {
        real: Vec<Real>,
        live_at: Vec<(i64, Vec<usize>)>,
    }

    fn made(entry: [Option<&'static str>; 4]) -> GuideEntry {
        let [published, reviewed, released, updated] = entry;
        GuideEntry {
            slug: "a-guide",
            lang: Lang::En,
            published: published.unwrap_or(""),
            updated,
            released,
            reviewed,
            reviewed_digest: None,
            pair: None,
        }
    }

    #[test]
    fn the_export_loads_whole() {
        let exported = read().unwrap();
        assert!(exported.guides.len() >= 336);
        assert!(exported.guides.iter().all(|e| has_guide_content(e.slug)));
        assert_eq!(exported.base.en, guide_base(Lang::En));
        assert_eq!(exported.base.vi, guide_base(Lang::Vi));
        assert!(exported.unlisted.iter().all(|u| guide_entry(u).is_some()));
    }

    #[test]
    fn unknown_slugs() {
        assert!(guide_entry("no-text").is_none());
        assert_eq!(guide_label("constructor"), "constructor");
        assert_eq!(guide_blurb("constructor"), "");
        assert!(is_guide_listed("no-text"));
        assert_eq!(guide_path("a b/é", Lang::Vi), "/huong-dan/a b/é");
    }

    #[test]
    fn made_entries_as_in_typescript() {
        let cases: Cases = serde_json::from_str(CASES).unwrap();
        for case in cases.made {
            let e = made(case.entry);
            let dates = guide_dates(&e);
            assert_eq!(
                (dates.published, dates.updated),
                case.dates,
                "{:?}",
                case.entry
            );
            let live: String = cases
                .at
                .iter()
                .map(|&at| {
                    if is_guide_live(&e, at, |_| true) {
                        '1'
                    } else {
                        '0'
                    }
                })
                .collect();
            assert_eq!(live, case.live, "{:?}", case.entry);
            assert!(!is_guide_live(&e, i64::from(u32::MAX) * 1000, |_| false));
        }
    }

    /// A hand-written entry, with the day of its last edit, and the unlisted pair.
    #[test]
    fn entries_no_carry_touches() {
        let e = guide_entry("muaban-net-alternative").unwrap();
        assert_eq!(guide_path(e.slug, e.lang), "/guides/muaban-net-alternative");
        let dates = guide_dates(e);
        assert_eq!(
            (dates.published, dates.updated),
            ("2026-11-19", Some("2027-01-01"))
        );
        assert_ne!(guide_label(e.slug), e.slug);
        assert!(!guide_blurb(e.slug).is_empty());
        for slug in ["goplus-rentals-ho-chi-minh-city", "goplus-thue-nha"] {
            assert!(!is_guide_listed(slug), "{slug}");
        }
        // 2027-12-31T00:00:00Z
        let live = live_guides(1_830_211_200_000);
        assert!(live.iter().any(|x| x.slug == e.slug));
        assert!(live.iter().all(|x| is_guide_listed(x.slug)));
    }

    /// Every real entry, against the gunzipped `oracle/full/registry.json.gz` recorded from the same TypeScript as the export.
    #[test]
    #[ignore = "needs the full recording in GUIDES_REGISTRY_RECORDING; stale after the next guide carry"]
    fn real_entries_as_in_typescript() {
        let path = std::env::var("GUIDES_REGISTRY_RECORDING").unwrap();
        let recording: Recording =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(recording.real.len(), guides().len());
        for (e, real) in guides().iter().zip(recording.real) {
            assert_eq!(e.slug, real.slug);
            assert_eq!(guide_path(e.slug, e.lang), real.path);
            assert_eq!(guide_label(e.slug), real.label, "{}", e.slug);
            assert_eq!(guide_blurb(e.slug), real.blurb, "{}", e.slug);
            assert_eq!(is_guide_listed(e.slug), real.listed, "{}", e.slug);
            let dates = guide_dates(e);
            assert_eq!(dates.published, real.dates.0, "{}", e.slug);
            assert_eq!(dates.updated, real.dates.1.as_deref(), "{}", e.slug);
        }
        for (at, expected) in recording.live_at {
            let index = |e: &&GuideEntry| guides().iter().position(|x| x.slug == e.slug);
            let got: Vec<usize> = live_guides(at).iter().filter_map(index).collect();
            assert_eq!(got, expected, "at {at}");
        }
    }
}
