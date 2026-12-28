//! `src/lib/teach-guides/registry.ts`; unit `shared:lib/teach-guides#1`, note `shared-lib_teach-guides-1.md`.
//!
//! The clusters, the list, the content slugs and the start paths are not typed here: `rust/contract/teach-guides.json` is
//! exported from the TypeScript, again after every guide carry. Others also import `TEACH_CLUSTERS` (`teach_clusters`) and
//! `TEACH_GUIDES` (`teach_guides`). `TEACH_SITE_PATHS` has no caller outside its test and is not ported (decision 2).
//! Every function takes the instant as `now_ms`: read the clock once for one answer, and never keep a released list.

use crate::guides_registry::GuideDates;
use crate::teach_guides_hub_path::TEACH_HUB_PATH;
use js_compat::{date, order::compare_utf16};
use serde::{Deserialize, Deserializer};
use std::{cmp::Ordering, sync::LazyLock};

/// What `teachGuideDates` throws for a slug the registry does not have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownGuide {
    pub slug: String,
}

impl std::fmt::Display for UnknownGuide {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "teach-guides: no registry entry for \"{}\"", self.slug)
    }
}

impl std::error::Error for UnknownGuide {}

pub const TEACH_BASE: &str = TEACH_HUB_PATH;

/// The day the hub's own copy last changed; exported like the list.
pub static TEACH_HUB_UPDATED: LazyLock<&'static str> = LazyLock::new(|| EXPORTED.hub_updated);

/// The headline of the hub; exported like the list.
pub static TEACH_HUB_H1: LazyLock<&'static str> = LazyLock::new(|| EXPORTED.hub_h1);

/// `&'static str` under another name: serde would otherwise borrow these from the input, which fails on an escape.
pub type Text = &'static str;

/// The texts live as long as the process: the file is read once. Owned first, so that a quote in a blurb still reads.
fn leaked<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    String::deserialize(d).map(|s| &*s.leak())
}

fn leaked_option<'de, D: Deserializer<'de>>(d: D) -> Result<Option<&'static str>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.map(|s| &*s.leak()))
}

fn leaked_list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<&'static str>, D::Error> {
    let owned = Vec::<String>::deserialize(d)?;
    Ok(owned.into_iter().map(|s| &*s.leak()).collect())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TeachCluster {
    Decide,
    Qualify,
    Jobs,
    Papers,
    Money,
    Arrive,
    Live,
    Classroom,
    Grow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TeachRail {
    Jobs,
    Homes,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TeachGuideEntry {
    #[serde(deserialize_with = "leaked")]
    pub slug: Text,
    pub cluster: TeachCluster,
    #[serde(deserialize_with = "leaked")]
    pub label: Text,
    #[serde(deserialize_with = "leaked")]
    pub blurb: Text,
    #[serde(deserialize_with = "leaked")]
    pub published: Text,
    #[serde(default, deserialize_with = "leaked_option")]
    pub updated: Option<Text>,
    #[serde(default, deserialize_with = "leaked_option")]
    pub released: Option<Text>,
    #[serde(default, deserialize_with = "leaked_option")]
    pub reviewed: Option<Text>,
    #[serde(default, deserialize_with = "leaked_option")]
    pub reviewed_digest: Option<Text>,
    pub rail: Option<TeachRail>,
    #[serde(default)]
    pub cornerstone: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusterInfo {
    pub id: TeachCluster,
    #[serde(deserialize_with = "leaked")]
    pub title: Text,
    #[serde(deserialize_with = "leaked")]
    pub lede: Text,
}

/// One row of the hub's "Start here".
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartPath {
    #[serde(deserialize_with = "leaked")]
    pub title: Text,
    #[serde(deserialize_with = "leaked_list")]
    pub slugs: Vec<Text>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Exported {
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "a test holds it to `TEACH_BASE`")
    )]
    #[serde(deserialize_with = "leaked")]
    base: Text,
    #[serde(deserialize_with = "leaked")]
    hub_updated: Text,
    #[serde(deserialize_with = "leaked")]
    hub_h1: Text,
    clusters: Vec<ClusterInfo>,
    guides: Vec<TeachGuideEntry>,
    #[serde(deserialize_with = "leaked_list")]
    content_slugs: Vec<Text>,
    start_paths: Vec<StartPath>,
}

/// The questions about the list, on a list handed in: the tests ask them about a recorded one.
impl Exported {
    fn entry(&self, slug: &str) -> Option<&TeachGuideEntry> {
        self.guides.iter().find(|e| e.slug == slug)
    }

    fn is_live(&self, slug: &str, published: &str, reviewed: Option<&str>, now_ms: i64) -> bool {
        is_released(published, reviewed, now_ms) && self.content_slugs.contains(&slug)
    }

    fn entry_is_live(&self, e: &TeachGuideEntry, now_ms: i64) -> bool {
        self.is_live(e.slug, e.published, e.reviewed, now_ms)
    }

    fn released(&self, now_ms: i64) -> Vec<&TeachGuideEntry> {
        let live = |e: &&TeachGuideEntry| self.entry_is_live(e, now_ms);
        self.guides.iter().filter(live).collect()
    }

    fn is_live_href(&self, href: &str, now_ms: i64) -> bool {
        let path = href.split(['?', '#']).next().unwrap_or("");
        let Some(slug) = path
            .strip_prefix(TEACH_BASE)
            .and_then(|rest| rest.strip_prefix('/'))
        else {
            return true;
        };
        self.entry(slug)
            .is_some_and(|e| self.entry_is_live(e, now_ms))
    }

    fn dates(&self, slug: &str) -> Result<GuideDates, UnknownGuide> {
        let e = self.entry(slug).ok_or_else(|| UnknownGuide {
            slug: slug.to_owned(),
        })?;
        Ok(guide_dates(e.published, e.reviewed, e.updated, e.released))
    }

    fn hub_newest(&self, live_slugs: &[&str], own: &str) -> Result<String, UnknownGuide> {
        let days = live_slugs
            .iter()
            .map(|slug| self.dates(slug).map(|d| d.updated.unwrap_or(d.published)))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(hub_newest(days, own))
    }
}

fn read() -> serde_json::Result<Exported> {
    serde_json::from_str(include_str!("../../../contract/teach-guides.json"))
}

/// The file is compiled in and a test reads it, so the empty list is never served.
static EXPORTED: LazyLock<Exported> = LazyLock::new(|| {
    read().unwrap_or_else(|error| {
        tracing::error!(%error, "teach-guides.json");
        Exported::default()
    })
});

/// `TEACH_CLUSTERS`, in the order of the hub.
pub fn teach_clusters() -> &'static [ClusterInfo] {
    &EXPORTED.clusters
}

/// `TEACH_GUIDES`: the hub's reading order, which is the order of llms.txt and the sitemap.
pub fn teach_guides() -> &'static [TeachGuideEntry] {
    &EXPORTED.guides
}

/// `TEACH_START_PATHS`.
pub fn teach_start_paths() -> &'static [StartPath] {
    &EXPORTED.start_paths
}

pub(crate) fn exported_content_slugs() -> &'static [&'static str] {
    &EXPORTED.content_slugs
}

/// JavaScript's `a > b` on two strings.
fn after(a: &str, b: &str) -> bool {
    compare_utf16(a, b) == Ordering::Greater
}

/// JavaScript's truthiness of an optional string: the empty one counts as missing.
fn given(value: Option<&str>) -> Option<&str> {
    value.filter(|v| !v.is_empty())
}

/// `vnToday`: the day in Vietnam (UTC+7). Empty where JavaScript throws a `RangeError`, which releases nothing.
pub fn vn_today(now_ms: i64) -> String {
    #[expect(
        clippy::cast_precision_loss,
        reason = "exact for every instant a JavaScript Date holds"
    )]
    let there = now_ms.saturating_add(7 * 3_600_000) as f64;
    let mut day = date::to_iso_string(there).unwrap_or_default();
    day.truncate(10);
    day
}

/// `isReleased`: reviewed, and both days reached.
pub fn is_released(published: &str, reviewed: Option<&str>, now_ms: i64) -> bool {
    let Some(reviewed) = given(reviewed) else {
        return false;
    };
    let today = vn_today(now_ms);
    !after(published, &today) && !after(reviewed, &today)
}

/// `releaseDate`: the recorded first day, else the later of the wave date and the review.
pub fn release_date<'a>(
    published: &'a str,
    reviewed: Option<&'a str>,
    released: Option<&'a str>,
) -> &'a str {
    if let Some(released) = given(released) {
        return released;
    }
    match given(reviewed) {
        Some(reviewed) if after(reviewed, published) => reviewed,
        _ => published,
    }
}

/// `isLive`: released, and its content is in the build.
pub fn is_live(slug: &str, published: &str, reviewed: Option<&str>, now_ms: i64) -> bool {
    EXPORTED.is_live(slug, published, reviewed, now_ms)
}

pub fn teach_path(slug: &str) -> String {
    format!("{TEACH_BASE}/{slug}")
}

pub fn released_guides(now_ms: i64) -> Vec<&'static TeachGuideEntry> {
    EXPORTED.released(now_ms)
}

pub fn guide_entry(slug: &str) -> Option<&'static TeachGuideEntry> {
    EXPORTED.entry(slug)
}

/// `isLiveTeachHref`: a teach guide must be released, every other address counts as live.
pub fn is_live_teach_href(href: &str, now_ms: i64) -> bool {
    EXPORTED.is_live_href(href, now_ms)
}

/// `guideDates`: the release day, and a later edit or second approval if there was one.
pub fn guide_dates(
    published: &'static str,
    reviewed: Option<&'static str>,
    updated: Option<&'static str>,
    released: Option<&'static str>,
) -> GuideDates {
    let first = release_date(published, reviewed, released);
    let reapproved = given(released).and(given(reviewed));
    let newest = [given(updated), reapproved]
        .into_iter()
        .flatten()
        .max_by(|a, b| compare_utf16(a, b));
    GuideDates {
        published: first,
        updated: newest.filter(|day| after(day, first)),
    }
}

/// `teachGuideDates`. It does not ask whether the guide is live.
pub fn teach_guide_dates(slug: &str) -> Result<GuideDates, UnknownGuide> {
    EXPORTED.dates(slug)
}

/// `hubNewest`: the latest of the guides' days and the hub's own.
pub fn hub_newest<'a>(guides: impl IntoIterator<Item = &'a str>, own: &'a str) -> String {
    let newest = guides
        .into_iter()
        .fold(own, |best, day| if after(day, best) { day } else { best });
    newest.to_owned()
}

/// `teachHubNewest`; the TypeScript's default for `own` is `TEACH_HUB_UPDATED`.
pub fn teach_hub_newest(live_slugs: &[&str], own: &str) -> Result<String, UnknownGuide> {
    EXPORTED.hub_newest(live_slugs, own)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::teach_guides_content_generated::{has_teach_content, teach_content_slugs};

    /// The second half of a row: the dates, or the text TypeScript threw.
    #[derive(Deserialize)]
    #[serde(rename_all = "lowercase")]
    enum Attempt<T> {
        Ok(T),
        Err(String),
    }

    #[derive(Deserialize)]
    struct Dates {
        published: String,
        updated: Option<String>,
    }

    type ReleaseDate = (String, Option<String>, Option<String>, String);
    type GuideDatesRow = (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        Option<String>,
    );

    /// Written by `oracle/cases.ts` from the TypeScript.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Cases {
        vn_today: Vec<(i64, String)>,
        released: Vec<(String, Option<String>, String)>,
        release_date: Vec<ReleaseDate>,
        guide_dates: Vec<GuideDatesRow>,
        live: Vec<(String, String)>,
        href: Vec<(String, String)>,
        released_at: Vec<(i64, Vec<usize>)>,
        guide: Vec<(String, Option<usize>, String, Attempt<Dates>)>,
        hub_newest: Vec<(Vec<String>, String, String)>,
        teach_hub_newest: Vec<(Vec<String>, Option<String>, Attempt<String>)>,
    }

    /// `ENO_TEACH_CASES` names the unpacked full recording (`oracle/full/`) for one run over all of it.
    fn cases() -> Cases {
        let text = match std::env::var("ENO_TEACH_CASES") {
            Ok(path) => std::fs::read_to_string(path).unwrap(),
            Err(_) => include_str!("../tests/fixtures/shared-lib_teach-guides-1.json").to_owned(),
        };
        serde_json::from_str(&text).unwrap()
    }

    /// The registry of the moment the cases were recorded, so that a guide carry leaves these tests alone.
    fn recorded() -> Exported {
        let text = include_str!("../tests/fixtures/shared-lib_teach-guides-1.registry.json");
        serde_json::from_str(text).unwrap()
    }

    fn leak(value: Option<&String>) -> Option<&'static str> {
        value.map(|v| &*v.clone().leak())
    }

    /// The instants of the "released" and "href" rows, in the order of the oracle.
    const GATE_TIMES: [i64; 5] = [
        1_791_737_999_000,
        1_791_738_000_000,
        1_792_022_400_000,
        1_793_491_200_000,
        1_893_456_000_000,
    ];
    const HREF_TIMES: [i64; 4] = [
        1_791_608_400_000,
        1_791_694_800_000,
        1_798_088_400_000,
        1_798_261_200_000,
    ];

    fn marks(times: &[i64], f: impl Fn(i64) -> bool) -> String {
        times
            .iter()
            .map(|&t| if f(t) { '1' } else { '0' })
            .collect()
    }

    #[test]
    fn the_export_reads_and_the_functions_answer_from_it() {
        let file = read().unwrap();
        assert_eq!(file.base, TEACH_BASE);
        assert_eq!(file.hub_updated, *TEACH_HUB_UPDATED);
        assert_eq!(file.hub_h1, *TEACH_HUB_H1);
        assert!(!TEACH_HUB_H1.is_empty() && !teach_clusters().is_empty());
        assert_eq!(teach_clusters().len(), file.clusters.len());
        assert!(!teach_guides().is_empty());
        assert_eq!(teach_content_slugs().len(), teach_guides().len());
        assert!(teach_guides().iter().all(|e| has_teach_content(e.slug)));
        let starts = teach_start_paths();
        assert!(!starts.is_empty());
        assert!(
            starts
                .iter()
                .flat_map(|p| &p.slugs)
                .all(|s| guide_entry(s).is_some())
        );
        let now = HREF_TIMES[3];
        let released: Vec<&str> = released_guides(now).iter().map(|e| e.slug).collect();
        for e in teach_guides() {
            let live = is_released(e.published, e.reviewed, now);
            assert_eq!(released.contains(&e.slug), live, "{}", e.slug);
            assert_eq!(is_live(e.slug, e.published, e.reviewed, now), live);
            assert_eq!(is_live_teach_href(&teach_path(e.slug), now), live);
            let day = teach_guide_dates(e.slug).unwrap();
            let newest = day.updated.unwrap_or(day.published);
            assert_eq!(teach_hub_newest(&[e.slug], "").unwrap(), newest);
        }
        assert!(!is_live_teach_href("/teach-in-vietnam/no-such-guide", now));
        assert!(teach_guide_dates("no-such-guide").is_err());
    }

    #[test]
    fn a_quote_in_a_text_still_reads() {
        let row = r#"{"slug":"a","cluster":"jobs","label":"\"b\"","blurb":"c\\d","published":"e","rail":"homes"}"#;
        let e: TeachGuideEntry = serde_json::from_str(row).unwrap();
        assert_eq!((e.label, e.blurb), ("\"b\"", "c\\d"));
        assert_eq!(
            (e.rail, e.cornerstone, e.reviewed),
            (Some(TeachRail::Homes), false, None)
        );
    }

    #[test]
    fn days_and_the_release_gate() {
        let cases = cases();
        for (now, day) in &cases.vn_today {
            // TypeScript slices the long form of a year past 9999 the same way.
            assert_eq!(&vn_today(*now), day, "{now}");
        }
        assert_eq!(vn_today(i64::MAX), "");
        for (published, reviewed, expected) in &cases.released {
            let got = marks(&GATE_TIMES, |t| {
                is_released(published, reviewed.as_deref(), t)
            });
            assert_eq!(&got, expected, "{published} {reviewed:?}");
        }
        for (published, reviewed, released, expected) in &cases.release_date {
            let got = release_date(published, reviewed.as_deref(), released.as_deref());
            assert_eq!(got, expected, "{published} {reviewed:?} {released:?}");
        }
        for (published, reviewed, updated, released, first, second) in &cases.guide_dates {
            let got = guide_dates(
                published.clone().leak(),
                leak(reviewed.as_ref()),
                leak(updated.as_ref()),
                leak(released.as_ref()),
            );
            assert_eq!(
                (got.published, got.updated),
                (first.as_str(), second.as_deref()),
                "{published} {reviewed:?} {updated:?} {released:?}"
            );
        }
    }

    #[test]
    fn the_registry_answers_as_the_typescript_does() {
        let (cases, registry) = (cases(), recorded());
        // Every third of the recorded instants, as the oracle took them.
        let thirds: Vec<i64> = cases.vn_today.iter().step_by(3).map(|r| r.0).collect();
        for (slug, expected) in &cases.live {
            let got = marks(&thirds, |t| {
                registry.is_live(slug, "2000-01-01", Some("2000-01-01"), t)
            });
            assert_eq!(&got, expected, "{slug}");
        }
        for (href, expected) in &cases.href {
            let got = marks(&HREF_TIMES, |t| registry.is_live_href(href, t));
            assert_eq!(&got, expected, "{href}");
        }
        for (now, expected) in &cases.released_at {
            let got: Vec<&str> = registry.released(*now).iter().map(|e| e.slug).collect();
            let expected: Vec<&str> = expected.iter().map(|&i| registry.guides[i].slug).collect();
            assert_eq!(got, expected, "{now}");
        }
        for (slug, place, path, dates) in &cases.guide {
            let expected = place.map(|i| registry.guides[i].slug);
            assert_eq!(registry.entry(slug).map(|e| e.slug), expected, "{slug}");
            assert_eq!(&teach_path(slug), path);
            match (registry.dates(slug), dates) {
                (Ok(got), Attempt::Ok(want)) => assert_eq!(
                    (got.published, got.updated),
                    (want.published.as_str(), want.updated.as_deref()),
                    "{slug}"
                ),
                (Err(got), Attempt::Err(want)) => assert_eq!(&got.to_string(), want),
                _ => panic!("{slug}: one side threw"),
            }
        }
    }

    #[test]
    fn the_hub_date() {
        let (cases, registry) = (cases(), recorded());
        for (guides, own, expected) in &cases.hub_newest {
            let got = hub_newest(guides.iter().map(String::as_str), own);
            assert_eq!(&got, expected, "{guides:?} {own}");
        }
        for (slugs, own, expected) in &cases.teach_hub_newest {
            let slugs: Vec<&str> = slugs.iter().map(String::as_str).collect();
            let own = own.as_deref().unwrap_or(registry.hub_updated);
            match (registry.hub_newest(&slugs, own), expected) {
                (Ok(got), Attempt::Ok(want)) => assert_eq!(&got, want),
                (Err(got), Attempt::Err(want)) => assert_eq!(&got.to_string(), want),
                _ => panic!("{slugs:?} {own}: one side threw"),
            }
        }
    }
}
