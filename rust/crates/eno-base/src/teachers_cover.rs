//! `src/lib/teachers/cover.ts`; unit `shared:lib/teachers#1`, note `shared-lib_teachers-1.md`.
//!
//! A teacher's free periods and the areas a school can look in. `coverDayShort`, `mergeStaleCover` and `COVER_RATE_PRESETS` are
//! the form's own; `coverCitiesFor` and `coverAreasForCities` have no caller. The cities and areas come from
//! `rust/contract/teacher-places.json`.

use std::sync::LazyLock;

use js_compat::order::compare_utf16;
use serde::Deserialize;

/// A part of a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Am,
    Pm,
    Eve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Day {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

pub const COVER_DAYS: [Day; 7] = [
    Day::Mon,
    Day::Tue,
    Day::Wed,
    Day::Thu,
    Day::Fri,
    Day::Sat,
    Day::Sun,
];

pub const COVER_PARTS: [Part; 3] = [Part::Am, Part::Pm, Part::Eve];

impl Day {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mon => "mon",
            Self::Tue => "tue",
            Self::Wed => "wed",
            Self::Thu => "thu",
            Self::Fri => "fri",
            Self::Sat => "sat",
            Self::Sun => "sun",
        }
    }

    const fn en(self) -> &'static str {
        match self {
            Self::Mon => "Monday",
            Self::Tue => "Tuesday",
            Self::Wed => "Wednesday",
            Self::Thu => "Thursday",
            Self::Fri => "Friday",
            Self::Sat => "Saturday",
            Self::Sun => "Sunday",
        }
    }

    const fn vi(self) -> &'static str {
        match self {
            Self::Mon => "Thứ 2",
            Self::Tue => "Thứ 3",
            Self::Wed => "Thứ 4",
            Self::Thu => "Thứ 5",
            Self::Fri => "Thứ 6",
            Self::Sat => "Thứ 7",
            Self::Sun => "Chủ nhật",
        }
    }
}

impl Part {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Am => "am",
            Self::Pm => "pm",
            Self::Eve => "eve",
        }
    }

    /// In small letters, as it stands after the day.
    const fn en(self) -> &'static str {
        match self {
            Self::Am => "morning",
            Self::Pm => "afternoon",
            Self::Eve => "evening",
        }
    }

    const fn vi(self) -> &'static str {
        match self {
            Self::Am => "Sáng",
            Self::Pm => "Chiều",
            Self::Eve => "Tối",
        }
    }
}

/// The 21 slots, `mon-am` to `sun-eve`: one key each, so that a teacher free on Monday afternoon and on Tuesday morning is not found
/// for Monday morning.
pub static COVER_SLOTS: LazyLock<Vec<String>> = LazyLock::new(|| {
    COVER_DAYS
        .iter()
        .flat_map(|d| COVER_PARTS.map(|p| format!("{}-{}", d.as_str(), p.as_str())))
        .collect()
});

pub struct CoverLimits {
    pub rate_min: i32,
    pub rate_max: i32,
    pub slots: usize,
    /// The database CHECK `TeacherProfile_cover_bounds` holds the same number.
    pub areas: usize,
}

pub const COVER_LIMITS: CoverLimits = CoverLimits {
    rate_min: 50_000,
    rate_max: 2_000_000,
    slots: COVER_DAYS.len() * COVER_PARTS.len(),
    areas: 60,
};

/// The notice a teacher agreed to. A grant under another version does not count.
pub const COVER_CONSENT_VERSION: &str = "2026-10-08";

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoverCity {
    pub key: &'static str,
    pub en: &'static str,
    pub vi: &'static str,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CoverArea {
    pub key: &'static str,
    /// The city it lies in; a whole city lies in itself.
    pub city: &'static str,
    pub en: &'static str,
    pub vi: &'static str,
    /// "All of ..."
    pub city_wide: bool,
    /// The abolished districts under an umbrella: Thủ Đức has d2 and d9.
    pub parts: Vec<&'static str>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
// The file is compiled in, so what it lends is for ever.
#[serde(bound(deserialize = "'de: 'static"))]
struct Tables {
    cover_cities: Vec<CoverCity>,
    cover_areas: Vec<CoverArea>,
}

fn read_tables() -> serde_json::Result<Tables> {
    serde_json::from_str(include_str!("../../../contract/teacher-places.json"))
}

/// The file is compiled in and a test reads it, so the empty tables are never served.
static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    read_tables().unwrap_or_else(|error| {
        tracing::error!(%error, "teacher-places.json");
        Tables::default()
    })
});

/// The 12 cities with cover, in their order.
pub static COVER_CITIES: LazyLock<&'static [CoverCity]> = LazyLock::new(|| &TABLES.cover_cities);

/// Each city whole, then its districts where it has any.
pub static COVER_AREAS: LazyLock<&'static [CoverArea]> = LazyLock::new(|| &TABLES.cover_areas);

/// `COVER_AREA_BY_KEY.get(key)`
pub fn cover_area(key: &str) -> Option<&'static CoverArea> {
    COVER_AREAS.iter().find(|a| a.key == key)
}

/// `mon-am`. Pieces after the second are not looked at.
pub fn parse_cover_slot(s: &str) -> Option<(Day, Part)> {
    let mut pieces = s.split('-');
    let (day, part) = (pieces.next()?, pieces.next()?);
    Some((
        COVER_DAYS.into_iter().find(|d| d.as_str() == day)?,
        COVER_PARTS.into_iter().find(|p| p.as_str() == part)?,
    ))
}

/// "Monday morning", "Sáng Thứ 2": Vietnamese names the part of the day first. English for every other language.
pub fn cover_slot_label(s: &str, lang: &str) -> String {
    match parse_cover_slot(s) {
        None => s.to_owned(),
        Some((day, part)) if lang == "vi" => format!("{} {}", part.vi(), day.vi()),
        Some((day, part)) => format!("{} {}", day.en(), part.en()),
    }
}

/// English for every language but Vietnamese: a place name is never machine-translated.
pub fn cover_area_label<'a>(key: &'a str, lang: &str) -> &'a str {
    match cover_area(key) {
        None => key,
        Some(area) if lang == "vi" => area.vi,
        Some(area) => area.en,
    }
}

/// What a school's area filter matches: a district also finds its umbrella and "all of the city"; a whole city finds every district.
pub fn cover_area_filter_keys(v: &str) -> Vec<String> {
    let Some(area) = cover_area(v) else {
        return vec![v.to_owned()];
    };
    let mut keys = vec![area.key];
    if area.city_wide {
        let districts = COVER_AREAS
            .iter()
            .filter(|a| a.city == area.key && !a.city_wide);
        keys.extend(districts.map(|a| a.key));
    } else {
        keys.extend(&area.parts);
        let umbrellas = COVER_AREAS.iter().filter(|a| a.parts.contains(&area.key));
        keys.extend(umbrellas.map(|a| a.key));
        keys.push(area.city);
    }
    keys.into_iter().map(str::to_owned).collect()
}

/// A stamp of the whole cover state, whatever the order of the lists: the form sends the one it loaded, and another one in the row
/// means that another window saved first.
pub fn cover_stamp(open: bool, slots: &[String], areas: &[String], rate: Option<i32>) -> String {
    let list = |items: &[String]| {
        let mut items: Vec<&str> = items.iter().map(String::as_str).collect();
        items.sort_by(|a, b| compare_utf16(a, b));
        items.join(",")
    };
    let rate = rate.map(|r| r.to_string()).unwrap_or_default();
    format!("{}|{}|{}|{rate}", u8::from(open), list(slots), list(areas))
}

/// The cases of `f` that `oracle/base.ts` recorded, for all files of the unit. With `ENO_TEACHERS_1_BASE` the full recording, unpacked.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) fn recorded(f: &str) -> Vec<serde_json::Value> {
    let full = std::env::var("ENO_TEACHERS_1_BASE").ok();
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let text = full.as_deref();
    text.unwrap_or(include_str!(
        "../tests/fixtures/shared-lib_teachers-1.jsonl"
    ))
    .lines()
    .map(|line| js_compat::json::parse(line).unwrap())
    .filter(|case| case["f"] == f)
    .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn the_tables_of_the_typescript() {
        assert!(read_tables().is_ok());
        let cities: Vec<Value> = COVER_CITIES
            .iter()
            .map(|c| json!({ "key": c.key, "en": c.en, "vi": c.vi }))
            .collect();
        let areas: Vec<Value> = COVER_AREAS
            .iter()
            .map(|a| {
                let mut row = json!({ "key": a.key, "city": a.city, "en": a.en, "vi": a.vi });
                if a.city_wide {
                    row["cityWide"] = json!(true);
                }
                if !a.parts.is_empty() {
                    row["parts"] = json!(a.parts);
                }
                row
            })
            .collect();
        let limits = json!({
            "rateMin": COVER_LIMITS.rate_min,
            "rateMax": COVER_LIMITS.rate_max,
            "slots": COVER_LIMITS.slots,
            "areas": COVER_LIMITS.areas,
        });
        let ours = [
            json!(COVER_CONSENT_VERSION),
            limits,
            json!(*COVER_SLOTS),
            json!(cities),
            json!(areas),
        ];
        let theirs = recorded("coverConstants");
        assert_eq!(ours[..], theirs[0]["out"].as_array().unwrap()[..5]);
    }

    #[test]
    fn slots() {
        let cases = recorded("slot");
        assert!(cases.len() > 100);
        for case in cases {
            let slot = case["in"][0].as_str().unwrap();
            let parsed = parse_cover_slot(slot).map(|(d, p)| [d.as_str(), p.as_str()]);
            let label = cover_slot_label(slot, case["in"][1].as_str().unwrap());
            assert_eq!(json!([parsed, label]), case["out"], "{case}");
        }
    }

    #[test]
    fn areas() {
        let cases = recorded("area");
        assert!(cases.len() > 50);
        for case in cases {
            let key = case["in"].as_str().unwrap();
            let labels = ["en", "vi", "ko"].map(|lang| cover_area_label(key, lang));
            let ours = json!([labels[0], labels[1], labels[2], cover_area_filter_keys(key)]);
            assert_eq!(ours, case["out"], "{case}");
        }
    }

    #[test]
    fn stamps() {
        let cases = recorded("stamp");
        assert!(cases.len() >= 60);
        for case in cases {
            let c = &case["in"];
            let list =
                |name: &str| -> Vec<String> { serde_json::from_value(c[name].clone()).unwrap() };
            let rate: Option<i32> = serde_json::from_value(c["coverRateVnd"].clone()).unwrap();
            let stamp = cover_stamp(
                c["coverOpen"] == true,
                &list("coverSlots"),
                &list("coverAreas"),
                rate,
            );
            assert_eq!(stamp, case["out"], "{case}");
        }
    }
}
