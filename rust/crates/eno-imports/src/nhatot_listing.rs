//! `src/lib/nhatot-listing.ts`; unit `shared:lib#34`, note `shared-lib-34.md`.
//!
//! Only what the server and the partner rows use: the starting rank, the post date, the street and point guards and the
//! city table. Staging, mapping and the run helpers serve the importer scripts, which stay TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::ranking_formula::{BrowseInput, browse_rank_score};
use js_compat::number::round;
use js_compat::text::{is_space, nfc, nfd, to_lower_case, trim, utf16_len};
use regress::Regex;

pub const NHATOT_SELLER_ID: &str = "nhatot-import-seller-0001";
pub const NHATOT_PRICE_UNIT: &str = "VND/month";
pub const NHATOT_STREET_MAX: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NhatotCity {
    pub region: u32,
    pub province_code: &'static str,
    /// What a row stores.
    pub city: &'static str,
    pub city_vi: &'static str,
    pub city_en: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NhatotCities {
    pub hcm: NhatotCity,
    pub hn: NhatotCity,
    pub dn: NhatotCity,
}

pub const NHATOT_CITIES: NhatotCities = NhatotCities {
    hcm: NhatotCity {
        region: 13000,
        province_code: "79",
        city: "Hồ Chí Minh",
        city_vi: "TP. Hồ Chí Minh",
        city_en: "Ho Chi Minh City",
    },
    hn: NhatotCity {
        region: 12000,
        province_code: "01",
        city: "Hà Nội",
        city_vi: "Hà Nội",
        city_en: "Hanoi",
    },
    dn: NhatotCity {
        region: 3017,
        province_code: "48",
        city: "Đà Nẵng",
        city_vi: "Đà Nẵng",
        city_en: "Da Nang",
    },
};

/// The patterns of TypeScript, as written. `None` only if one did not compile, and then every name is refused.
struct StreetPatterns {
    numbered: [Regex; 5],
    alley: Regex,
    plain: Regex,
    non_latin: Regex,
}

static STREET: LazyLock<Option<StreetPatterns>> = LazyLock::new(|| {
    let re = |source: &str, flags: &str| Regex::with_flags(source, flags).ok();
    Some(StreetPatterns {
        numbered: [
            re(r"^đường số [0-9]{1,3}[a-z]?$", "iu")?,
            re(r"^đường [0-9]{1,3}[a-z]?$", "iu")?,
            re(
                r"^(?:đường )?(?:quốc lộ|ql|tỉnh lộ|tl|hương lộ|đường tỉnh|đt) ?[0-9]{1,3}[a-z]?$",
                "iu",
            )?,
            re(
                r"^(?:(?:đường|phố) )?(?:[1-9]|[12][0-9]|3[01]) tháng (?:[1-9]|1[0-2])$",
                "iu",
            )?,
            re(
                r"^(?:đường|phố) (?:[1-9]|[12][0-9]|3[01]) ?\/ ?(?:[1-9]|1[0-2])$",
                "iu",
            )?,
        ],
        alley: re(
            r"(?<![\p{L}\p{M}])(?:hem|kiêt|kiet|ngo|ngach|sô|so|sn)(?![\p{L}\p{M}])",
            "u",
        )?,
        plain: re(r"^[\p{L}\p{M}][\p{L}\p{M} .'’-]*$", "u")?,
        non_latin: re(r"(?=\p{L})\P{Script=Latin}", "u")?,
    })
});

/// `browseRankScore` of a new row: not featured, no views, no contacts. `posted_at_ms` is a `Date`'s whole number.
fn starting_input(posted_at_ms: f64, seller_trust: f64) -> BrowseInput {
    BrowseInput {
        trust: seller_trust,
        posted_ms: posted_at_ms as i64,
        featured: false,
        views: 0,
        contacts: 0,
    }
}

/// The `rankScore` an imported row is created with: the browse score, fed the source's post date.
#[must_use]
pub fn nhatot_starting_rank(posted_at_ms: f64, seller_trust: f64, now_ms: f64) -> f64 {
    browse_rank_score(&starting_input(posted_at_ms, seller_trust), now_ms as i64)
}

/// The source's post date in milliseconds, never later than `now_ms`, or `None` when there is none.
/// `Some(NaN)` is TypeScript's `Invalid Date`.
#[must_use]
pub fn nhatot_posted_at(list_time: Option<f64>, now_ms: f64) -> Option<f64> {
    let t = list_time.filter(|t| t.is_finite() && *t > 0.0)?;
    // `Math.min` keeps a NaN, `f64::min` drops it; `new Date` cuts the fraction and refuses what is out of range.
    let ms = if now_ms.is_nan() {
        now_ms
    } else {
        t.min(now_ms)
    };
    Some(if ms.abs() > 8.64e15 {
        f64::NAN
    } else {
        ms.trunc() + 0.0
    })
}

/// Without the five tone marks, lower case: what the alley words are looked for in.
fn toneless(v: &str) -> String {
    let bare: String = nfd(v)
        .chars()
        .filter(|c| !matches!(c, '\u{300}' | '\u{301}' | '\u{303}' | '\u{309}' | '\u{323}'))
        .collect();
    to_lower_case(&nfc(&bare))
}

/// A street name without a door or alley number in it, or `None`.
#[must_use]
pub fn nhatot_street_name(raw: Option<&str>) -> Option<String> {
    let normal = nfc(raw?);
    // `.replace(/\s+/g, ' ')`
    let mut spaced = String::with_capacity(normal.len());
    let mut in_space = false;
    for c in normal.chars() {
        let space = is_space(c);
        if !space {
            spaced.push(c);
        } else if !in_space {
            spaced.push(' ');
        }
        in_space = space;
    }
    let edge = |c: char| is_space(c) || matches!(c, ',' | '.' | ';' | ':' | '–' | '-');
    let v = trim(spaced.trim_matches(edge));
    if v.is_empty() {
        return None;
    }
    let p = STREET.as_ref()?;
    let found = |re: &Regex, s: &str| re.find(s).is_some();
    if p.numbered.iter().any(|re| found(re, v)) {
        return Some(v.to_owned());
    }
    let refused = found(&p.alley, &toneless(v))
        || !found(&p.plain, v)
        || found(&p.non_latin, v)
        || utf16_len(v) > NHATOT_STREET_MAX;
    (!refused).then(|| v.to_owned())
}

/// `(lat, lng)` inside Vietnam's box, rounded to three decimals, or `None`.
#[must_use]
pub fn nhatot_coords(lat: Option<f64>, lng: Option<f64>) -> Option<(f64, f64)> {
    let within = |v: Option<f64>, lo: f64, hi: f64| v.filter(|v| *v >= lo && *v <= hi);
    let (lat, lng) = (within(lat, 8.0, 24.0)?, within(lng, 102.0, 110.0)?);
    Some((round(lat * 1000.0) / 1000.0, round(lng * 1000.0) / 1000.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const STREETS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/nhatot_street.jsonl"
    ));
    const NUMBERS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/nhatot_numbers.jsonl"
    ));

    fn cases(text: &'static str) -> impl Iterator<Item = (&'static str, Value)> {
        text.lines()
            .map(|l| (l, serde_json::from_str(l).unwrap_or(Value::Null)))
    }

    /// The recording writes what JSON cannot hold as a word.
    fn number(v: &Value) -> Option<f64> {
        match v.as_str() {
            Some("NaN") => Some(f64::NAN),
            Some("Infinity") => Some(f64::INFINITY),
            Some("-Infinity") => Some(f64::NEG_INFINITY),
            _ => v.as_f64(),
        }
    }

    #[test]
    fn street_names_of_typescript() {
        let mut n = 0;
        for (line, case) in cases(STREETS) {
            let got = nhatot_street_name(case["in"].as_str());
            assert_eq!(got.as_deref(), case["out"].as_str(), "{line}");
            n += 1;
        }
        assert!(n > 500, "{n}");
    }

    #[test]
    fn points_and_dates_of_typescript() {
        let (mut points, mut dates) = (0, 0);
        for (line, case) in cases(NUMBERS) {
            if case["f"] == "coords" {
                let got = nhatot_coords(number(&case["a"]), number(&case["b"]));
                let want = case["out"]
                    .as_array()
                    .map(|p| (number(&p[0]), number(&p[1])));
                let got = got.map(|(lat, lng)| (Some(lat), Some(lng)));
                assert_eq!(got, want, "{line}");
                points += 1;
            } else if case["f"] == "posted" {
                let now = number(&case["b"]).unwrap_or(f64::NAN);
                let got = nhatot_posted_at(number(&case["a"]), now);
                match number(&case["out"]) {
                    None => assert_eq!(got, None, "{line}"),
                    Some(want) if want.is_nan() => {
                        assert!(got.is_some_and(f64::is_nan), "{line}");
                    }
                    Some(want) => assert_eq!(got, Some(want), "{line}"),
                }
                dates += 1;
            }
        }
        assert!(points > 100 && dates > 50, "{points} {dates}");
    }

    #[test]
    fn a_new_row_has_no_demand() {
        let l = starting_input(1_700_000_000_000.0, 72.5);
        assert_eq!(
            (l.trust, l.posted_ms, l.featured, l.views, l.contacts),
            (72.5, 1_700_000_000_000, false, 0, 0)
        );
    }

    fn ranks_are_those_of_typescript(rank: impl Fn(f64, f64, f64) -> f64) {
        let mut n = 0;
        for (line, case) in cases(NUMBERS).filter(|(_, c)| c["f"] == "rank") {
            let [posted, trust, now] =
                ["a", "b", "c"].map(|k| number(&case[k]).unwrap_or(f64::NAN));
            let got = rank(posted, trust, now);
            let want = number(&case["out"]).unwrap_or(f64::NAN);
            assert!((got - want).abs() < 1e-12, "{line}: {got}");
            n += 1;
        }
        assert!(n > 50, "{n}");
    }

    #[test]
    fn starting_rank_of_typescript() {
        ranks_are_those_of_typescript(nhatot_starting_rank);
    }

    #[test]
    fn the_cities_of_typescript() {
        let mut n = 0;
        for (line, case) in cases(NUMBERS).filter(|(_, c)| c["f"] == "cities") {
            let all = [NHATOT_CITIES.hcm, NHATOT_CITIES.hn, NHATOT_CITIES.dn]
                .map(|c| json!([c.region, c.province_code, c.city, c.city_vi, c.city_en]));
            assert_eq!(json!(all), case["out"], "{line}");
            assert_eq!(json!([NHATOT_SELLER_ID, NHATOT_STREET_MAX]), case["ids"]);
            n += 1;
        }
        assert_eq!(n, 1);
    }
}
