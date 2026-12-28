//! `src/lib/rum/shared.ts`, the half the server uses: the closed sets a page-speed beacon may name, the ranges of its numbers and the
//! buckets they land in. The browser's half (the kind of page, the wire type, the endpoint) stays TypeScript; the report script reads
//! the same edges there, so a test holds every table here to `rust/contract/rum.json`.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::utf16_len;
use serde_json::Value;

pub const RUM_VERSION: u8 = 1;

pub const RUM_ROUTES: [&str; 10] = [
    "home", "category", "listing", "teacher", "search", "store", "chat", "account", "content",
    "other",
];

/// `isRumRoute`: the word where it is one of the page kinds.
#[must_use]
pub fn rum_route(v: Option<&Value>) -> Option<&'static str> {
    one_of(&RUM_ROUTES, v)
}

pub const RUM_METRICS: [&str; 6] = ["ttfb", "fcp", "lcp", "cls", "inp", "hyd"];

pub const RUM_COLOS: [&str; 8] = ["HKG", "SIN", "SGN", "HAN", "BKK", "KUL", "TPE", "NRT"];

pub const RUM_EDGE_STATES: [&str; 9] = [
    "HIT", "STALE", "TIER", "MISS", "DYN", "PASS", "ORIGIN", "BROWSER", "NONE",
];

pub const RUM_APP_CACHE: [&str; 4] = ["HIT", "STALE", "MISS", "REVALIDATED"];

pub const RUM_LCP_KINDS: [&str; 3] = ["img", "text", "video"];

pub const RUM_CLS_WHERE: [&str; 7] = [
    "header", "nav", "main", "aside", "footer", "dialog", "other",
];
pub const RUM_CLS_WHAT: [&str; 5] = ["img", "video", "iframe", "text", "block"];
pub const RUM_CLS_WHEN: [&str; 2] = ["landing", "after-nav"];

/// The word of `set` that `v` is, exactly; `None` for anything else.
#[must_use]
pub fn one_of(set: &[&'static str], v: Option<&Value>) -> Option<&'static str> {
    let word = v.and_then(Value::as_str)?;
    set.iter().copied().find(|one| *one == word)
}

/// `clsPartOf`: `<where>.<what>.<when>` as sent, or `None` when a piece is not one of the closed labels.
#[must_use]
pub fn cls_part_of(v: Option<&Value>) -> Option<&str> {
    let part = v.and_then(Value::as_str).filter(|s| utf16_len(s) <= 32)?;
    let pieces: Vec<&str> = part.split('.').collect();
    matches!(pieces.as_slice(), [place, what, when]
        if RUM_CLS_WHERE.contains(place) && RUM_CLS_WHAT.contains(what) && RUM_CLS_WHEN.contains(when))
    .then_some(part)
}

/// `navigator.deviceMemory` as a tier.
#[must_use]
pub fn memory_tier(v: Option<&Value>) -> Option<u8> {
    let gb = v
        .and_then(Value::as_f64)
        .filter(|gb| gb.is_finite() && *gb > 0.0)?;
    Some(if gb <= 1.0 {
        1
    } else if gb <= 2.0 {
        2
    } else if gb <= 4.0 {
        4
    } else {
        8
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RumScale {
    Ms,
    Ttfb,
    Inp,
    /// The score × 1000.
    Cls,
    Origin,
    /// Seconds on screen.
    Stay,
    /// Further pages opened.
    Steps,
}

const MS: &[i32] = &[
    0, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000, 1200, 1400, 1600, 1800, 2000, 2250, 2500,
    2750, 3000, 3500, 4000, 4500, 5000, 6000, 7000, 8000, 9000, 10000, 12000, 15000, 20000, 30000,
];
const TTFB: &[i32] = &[
    0, 50, 100, 150, 200, 250, 300, 350, 400, 500, 600, 700, 800, 1000, 1200, 1500, 1800, 2200,
    2600, 3000, 4000, 5000, 7500, 10000, 20000,
];
const INP: &[i32] = &[
    0, 25, 50, 75, 100, 125, 150, 175, 200, 250, 300, 350, 400, 500, 600, 800, 1000, 1500, 2000,
    3000, 5000,
];
const CLS: &[i32] = &[
    0, 10, 25, 50, 75, 100, 150, 200, 250, 300, 400, 500, 750, 1000, 1500, 2500,
];
const ORIGIN: &[i32] = &[
    0, 10, 20, 30, 40, 50, 60, 80, 100, 125, 150, 200, 250, 300, 400, 500, 750, 1000, 1500, 2000,
    3000, 5000, 10000,
];
const STAY: &[i32] = &[0, 5, 10, 20, 30, 45, 60, 90, 120, 180, 300, 600, 1200];
const STEPS: &[i32] = &[0, 1, 2, 3, 5, 10];

impl RumScale {
    pub const ALL: [Self; 7] = [
        Self::Ms,
        Self::Ttfb,
        Self::Inp,
        Self::Cls,
        Self::Origin,
        Self::Stay,
        Self::Steps,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ms => "ms",
            Self::Ttfb => "ttfb",
            Self::Inp => "inp",
            Self::Cls => "cls",
            Self::Origin => "origin",
            Self::Stay => "stay",
            Self::Steps => "steps",
        }
    }

    /// The lower edges, which are the stored bucket ids.
    #[must_use]
    pub const fn edges(self) -> &'static [i32] {
        match self {
            Self::Ms => MS,
            Self::Ttfb => TTFB,
            Self::Inp => INP,
            Self::Cls => CLS,
            Self::Origin => ORIGIN,
            Self::Stay => STAY,
            Self::Steps => STEPS,
        }
    }
}

/// `bucketOf`: the largest edge ≤ `v`, and the first edge for what is under all of them.
#[must_use]
pub fn bucket_of(scale: RumScale, v: f64) -> i32 {
    let edges = scale.edges().iter().copied();
    edges
        .take_while(|edge| f64::from(*edge) <= v)
        .last()
        .unwrap_or(0)
}

/// `RUM_MAX`: the largest accepted value of each number, in its own units (cls raw).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RumMax {
    pub ttfb: f64,
    pub fcp: f64,
    pub lcp: f64,
    pub hyd: f64,
    pub hydx: f64,
    pub inp: f64,
    pub cls: f64,
    pub origin: f64,
    pub app: f64,
    pub nav: f64,
    pub stay: f64,
    pub steps: f64,
}

pub const RUM_MAX: RumMax = RumMax {
    ttfb: 120_000.0,
    fcp: 120_000.0,
    lcp: 120_000.0,
    hyd: 120_000.0,
    hydx: 120_000.0,
    inp: 60_000.0,
    cls: 50.0,
    origin: 60_000.0,
    app: 60_000.0,
    nav: 20_000.0,
    stay: 86_400.0,
    steps: 1_000.0,
};

/// The soft navigations one beacon may carry; the rest are dropped.
pub const RUM_MAX_NAVS: usize = 8;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    const CONTRACT: &str = include_str!("../../../contract/rum.json");
    const RECORDED: &str = include_str!("../tests/fixtures/area-page-speed-1-shared.jsonl");

    #[test]
    fn every_table_is_the_one_typescript_exports() {
        let contract: Value = serde_json::from_str(CONTRACT).unwrap();
        let edges: serde_json::Map<String, Value> = RumScale::ALL
            .iter()
            .map(|scale| (scale.as_str().to_owned(), json!(scale.edges())))
            .collect();
        let max = RUM_MAX;
        let max = [
            ("ttfb", max.ttfb),
            ("fcp", max.fcp),
            ("lcp", max.lcp),
            ("hyd", max.hyd),
            ("hydx", max.hydx),
            ("inp", max.inp),
            ("cls", max.cls),
            ("origin", max.origin),
            ("app", max.app),
            ("nav", max.nav),
            ("stay", max.stay),
            ("steps", max.steps),
        ];
        assert_eq!(contract["version"], json!(RUM_VERSION));
        assert_eq!(contract["routes"], json!(RUM_ROUTES));
        assert_eq!(contract["metrics"], json!(RUM_METRICS));
        assert_eq!(contract["colos"], json!(RUM_COLOS));
        assert_eq!(contract["edgeStates"], json!(RUM_EDGE_STATES));
        assert_eq!(contract["appCache"], json!(RUM_APP_CACHE));
        assert_eq!(contract["lcpKinds"], json!(RUM_LCP_KINDS));
        assert_eq!(contract["clsWhere"], json!(RUM_CLS_WHERE));
        assert_eq!(contract["clsWhat"], json!(RUM_CLS_WHAT));
        assert_eq!(contract["clsWhen"], json!(RUM_CLS_WHEN));
        assert_eq!(contract["edges"], Value::Object(edges));
        assert_eq!(contract["maxNavs"], json!(RUM_MAX_NAVS));
        let recorded = contract["max"].as_object().unwrap();
        assert_eq!(recorded.len(), max.len());
        for (name, value) in max {
            assert_eq!(recorded[name].as_f64(), Some(value), "{name}");
        }
    }

    /// `["b", scale, value, bucket]`, `["c", sent, part]`, `["m", sent, tier]`, as `oracle/shared.ts` recorded them.
    #[test]
    fn the_functions_answer_as_typescript_does() {
        let mut cases = 0;
        for line in RECORDED.lines() {
            let case: Vec<Value> = serde_json::from_str(line).unwrap();
            cases += 1;
            match case[0].as_str().unwrap() {
                "b" => {
                    let scale = RumScale::ALL
                        .into_iter()
                        .find(|s| case[1] == s.as_str())
                        .unwrap();
                    let got = bucket_of(scale, case[2].as_f64().unwrap());
                    assert_eq!(json!(got), case[3], "{line}");
                }
                "c" => assert_eq!(json!(cls_part_of(case.get(1))), case[2], "{line}"),
                "m" => assert_eq!(json!(memory_tier(case.get(1))), case[2], "{line}"),
                _ => assert_eq!(json!(rum_route(case.get(1)).is_some()), case[2], "{line}"),
            }
        }
        assert!(cases > 500, "{cases}");
    }
}
