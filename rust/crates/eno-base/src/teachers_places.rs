//! `src/lib/teachers/places.ts`; unit `shared:lib/teachers#6`, note `shared-lib_teachers-6.md`.
//!
//! Others also import `HUBS`, `PROVINCE_PLACES`, `TOWN_ALIASES`.
//!
//! The one place vocabulary of the teacher profile. The order of [`PLACE_KEYS`] is the stored order.
//! The province and cover tables come from `rust/contract/teacher-places.json`.

use std::sync::LazyLock;

use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

pub const ONLINE: &str = "online";

pub const ANYWHERE: &str = "anywhere";

pub const HCMC: &str = "ho-chi-minh-city";

pub const HANOI: &str = "ha-noi";

/// The database CHECK `TeacherProfile_teach_bounds` holds the same number.
pub const MAX_TEACH_AREAS: usize = 60;

/// "Where are you now?"; a row without an answer is `None`, never a default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LivesIn {
    City,
    Elsewhere,
    Abroad,
}

impl LivesIn {
    /// Exactly one of the three stored words, else `None`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "city" => Some(Self::City),
            "elsewhere" => Some(Self::Elsewhere),
            "abroad" => Some(Self::Abroad),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PlaceSituation<'a> {
    pub lives_in: Option<LivesIn>,
    /// A hub slug when `lives_in` is `City`, else empty.
    pub current_city: &'a str,
    /// A province code when `lives_in` is `Elsewhere`, else empty.
    pub current_province: &'a str,
    pub job_types: &'a [String],
}

/// The 12 city chips, in the order of `COVER_CITIES`.
pub static HUBS: [&str; 12] = [
    HCMC,
    HANOI,
    "da-nang",
    "hai-phong",
    "can-tho",
    "hue",
    "khanh-hoa",
    "lam-dong",
    "dong-nai",
    "binh-duong",
    "vung-tau",
    "phu-quoc",
];

/// Provinces a city chip covers whole.
const CHIP_PROVINCES: [&str; 7] = ["01", "31", "46", "48", "75", "79", "92"];

/// `HUB_PROVINCE[h]`: the province of a hub.
pub fn hub_province(h: &str) -> Option<&'static str> {
    Some(match h {
        HCMC | "binh-duong" | "vung-tau" => "79",
        HANOI => "01",
        "da-nang" => "48",
        "hai-phong" => "31",
        "can-tho" => "92",
        "hue" => "46",
        "khanh-hoa" => "56",
        "lam-dong" => "68",
        "dong-nai" => "75",
        "phu-quoc" => "91",
        _ => return None,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Province {
    code: &'static str,
    name: &'static str,
    name_en: &'static str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct City {
    key: &'static str,
    en: &'static str,
    vi: &'static str,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Area {
    key: &'static str,
    city: &'static str,
    en: &'static str,
    vi: &'static str,
    city_wide: bool,
    parts: Vec<&'static str>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
// The file is compiled in, so what it lends is for ever.
#[serde(bound(deserialize = "'de: 'static"))]
struct Tables {
    provinces: Vec<Province>,
    cover_cities: Vec<City>,
    cover_areas: Vec<Area>,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvincePlace {
    pub key: String,
    pub code: &'static str,
    pub name: &'static str,
    pub name_en: &'static str,
}

/// The 27 provinces a teacher may pick under "Somewhere else in Vietnam".
pub static PROVINCE_PLACES: LazyLock<Vec<ProvincePlace>> = LazyLock::new(|| {
    TABLES
        .provinces
        .iter()
        .filter(|p| !CHIP_PROVINCES.contains(&p.code))
        .map(|p| ProvincePlace {
            key: format!("p-{}", p.code),
            code: p.code,
            name: p.name,
            name_en: p.name_en,
        })
        .collect()
});

/// The curated HCMC districts.
pub static HCMC_DISTRICT_KEYS: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| district_keys_of(HCMC));

/// Hà Nội's districts.
pub static HANOI_DISTRICT_KEYS: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| district_keys_of(HANOI));

/// The cities split into districts, in hub order.
pub static DISTRICT_CITIES: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    TABLES
        .cover_cities
        .iter()
        .map(|c| c.key)
        .filter(|c| !district_keys_of(c).is_empty())
        .collect()
});

/// Every teach-area key, in the canonical (stored) order.
pub static PLACE_KEYS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let mut keys = vec![ONLINE];
    keys.extend(TABLES.cover_areas.iter().map(|a| a.key));
    keys.extend(PROVINCE_PLACES.iter().map(|p| p.key.as_str()));
    keys.push(ANYWHERE);
    keys
});

pub struct TownAlias {
    pub name: &'static str,
    pub name_en: &'static str,
    /// A hub or a province key.
    pub to: &'static str,
}

const fn town(name: &'static str, name_en: &'static str, to: &'static str) -> TownAlias {
    TownAlias { name, name_en, to }
}

/// Towns people type that are not a chip or a province name.
pub static TOWN_ALIASES: [TownAlias; 7] = [
    town("Hội An", "Hoi An", "da-nang"),
    town("Quy Nhơn", "Quy Nhon", "p-52"),
    town("Vinh", "Vinh", "p-40"),
    town("Hạ Long", "Ha Long", "p-22"),
    town("Phan Thiết", "Phan Thiet", "p-68"),
    town("Biên Hòa", "Bien Hoa", "dong-nai"),
    town("Thủ Dầu Một", "Thu Dau Mot", "binh-duong"),
];

fn cover_area(k: &str) -> Option<&'static Area> {
    TABLES.cover_areas.iter().find(|a| a.key == k)
}

fn district(k: &str) -> Option<&'static Area> {
    cover_area(k).filter(|a| !a.city_wide)
}

fn province_by_key(k: &str) -> Option<&'static ProvincePlace> {
    PROVINCE_PLACES.iter().find(|p| p.key == k)
}

fn place_index(k: &str) -> Option<usize> {
    PLACE_KEYS.iter().position(|key| *key == k)
}

/// `CITY_PROVINCE[h]`: the province string `Listing.city` stores for a hub.
pub fn city_province(h: &str) -> Option<&'static str> {
    hub_province(h).map(|code| province_name(code, "vi"))
}

/// `Object.entries(CITY_PROVINCE)`, in hub order (the first hub of a province wins a reverse lookup).
pub static CITY_PROVINCE: LazyLock<Vec<(&'static str, &'static str)>> = LazyLock::new(|| {
    HUBS.iter()
        .filter_map(|h| city_province(h).map(|name| (*h, name)))
        .collect()
});

pub fn is_hub(k: &str) -> bool {
    HUBS.contains(&k)
}

pub fn is_hcmc_district(k: &str) -> bool {
    HCMC_DISTRICT_KEYS.contains(&k)
}

pub fn is_hanoi_district(k: &str) -> bool {
    city_of_district(k) == Some(HANOI)
}

/// A district of either city.
pub fn is_city_district(k: &str) -> bool {
    district(k).is_some()
}

pub fn is_place_key(k: &str) -> bool {
    place_index(k).is_some()
}

pub fn is_pickable_province(k: &str) -> bool {
    PROVINCE_PLACES.iter().any(|p| p.code == k)
}

pub fn city_of_district(k: &str) -> Option<&'static str> {
    district(k).map(|a| a.city)
}

pub fn district_keys_of(city: &str) -> Vec<&'static str> {
    TABLES
        .cover_areas
        .iter()
        .filter(|a| a.city == city && !a.city_wide)
        .map(|a| a.key)
        .collect()
}

/// `p-52` gives `52`.
pub fn province_code_of_key(k: &str) -> Option<&'static str> {
    province_by_key(k).map(|p| p.code)
}

/// `None` when a city chip covers that province whole, or the code is unknown.
pub fn province_key_of(code: &str) -> Option<&'static str> {
    PROVINCE_PLACES
        .iter()
        .find(|p| p.code == code)
        .map(|p| p.key.as_str())
}

pub fn hubs_in_province(code: &str) -> Vec<&'static str> {
    HUBS.iter()
        .copied()
        .filter(|h| hub_province(h) == Some(code))
        .collect()
}

/// The province a place key lies in, or `None` (online, anywhere, unknown).
pub fn province_of_place(k: &str) -> Option<&'static str> {
    if is_hub(k) {
        return hub_province(k);
    }
    match city_of_district(k) {
        Some(city) => hub_province(city),
        None => province_code_of_key(k),
    }
}

/// Known keys only, deduplicated, in canonical order.
fn canonical<'a>(keys: impl Iterator<Item = &'a str>) -> Vec<&'static str> {
    let mut found: Vec<usize> = keys.filter_map(place_index).collect();
    found.sort_unstable();
    found.dedup();
    found
        .into_iter()
        .filter_map(|i| PLACE_KEYS.get(i).copied())
        .collect()
}

/// The teacher's home province code; `None` abroad or unanswered.
pub fn home_province(s: &PlaceSituation<'_>) -> Option<&'static str> {
    match s.lives_in {
        Some(LivesIn::City) => hub_province(s.current_city),
        Some(LivesIn::Elsewhere) => PROVINCE_PLACES
            .iter()
            .find(|p| p.code == s.current_province)
            .map(|p| p.code),
        Some(LivesIn::Abroad) | None => None,
    }
}

/// Every place in the teacher's home province.
pub fn home_area_keys(s: &PlaceSituation<'_>) -> Vec<&'static str> {
    let Some(home) = home_province(s) else {
        return Vec::new();
    };
    PLACE_KEYS
        .iter()
        .copied()
        .filter(|k| *k != ONLINE && *k != ANYWHERE && province_of_place(k) == Some(home))
        .collect()
}

/// May the teacher list places away from home?
pub fn relocation_allowed(s: &PlaceSituation<'_>) -> bool {
    match s.lives_in {
        Some(LivesIn::Abroad) => true,
        Some(LivesIn::City | LivesIn::Elsewhere) => s
            .job_types
            .iter()
            .any(|j| j == "fulltime" || j == "parttime"),
        None => false,
    }
}

/// The hubs outside the teacher's home area.
pub fn other_city_keys(s: &PlaceSituation<'_>) -> Vec<&'static str> {
    let home = home_area_keys(s);
    HUBS.iter().copied().filter(|h| !home.contains(h)).collect()
}

/// The one normaliser of a teach-area list. `raw` is whatever the request held.
pub fn normalize_teach_areas(raw: &Value, s: &PlaceSituation<'_>) -> Vec<String> {
    let given = raw.as_array().map_or(&[][..], Vec::as_slice);
    let mut keys = canonical(given.iter().filter_map(Value::as_str));
    for city in DISTRICT_CITIES.iter() {
        if keys.contains(city) {
            keys.retain(|k| city_of_district(k) != Some(*city));
        }
    }
    for area in &TABLES.cover_areas {
        if !area.parts.is_empty() && keys.contains(&area.key) {
            keys.retain(|k| !area.parts.contains(k));
        }
    }
    if s.lives_in.is_some() {
        let home = home_area_keys(s);
        let away = relocation_allowed(s);
        let other_city = |k: &str| is_hub(k) && !home.contains(&k);
        keys.retain(|k| {
            *k == ONLINE || home.contains(k) || (away && (*k == ANYWHERE || other_city(k)))
        });
        if keys.contains(&ANYWHERE) {
            keys.retain(|k| !other_city(k));
        }
    }
    keys.into_iter()
        .take(MAX_TEACH_AREAS)
        .map(str::to_owned)
        .collect()
}

/// The teach areas inside the home area that are cover areas, in cover-area order.
pub fn cover_reach_of(s: &PlaceSituation<'_>, teach_areas: &[String]) -> Vec<&'static str> {
    let home = home_area_keys(s);
    TABLES
        .cover_areas
        .iter()
        .map(|a| a.key)
        .filter(|k| home.contains(k) && teach_areas.iter().any(|t| t == k))
        .collect()
}

pub fn home_has_cover(s: &PlaceSituation<'_>) -> bool {
    home_area_keys(s).iter().any(|k| cover_area(k).is_some())
}

/// What a school's "Can teach in" filter matches. The order is not the canonical one.
pub fn work_in_filter_keys(value: &str) -> Vec<String> {
    work_in_filter_keys_with(value, crate::teachers_cover::cover_area_filter_keys)
}

/// [`work_in_filter_keys`] with `coverAreaFilterKeys` (the file of another unit) handed in.
fn work_in_filter_keys_with(
    value: &str,
    cover_area_filter_keys: impl FnOnce(&str) -> Vec<String>,
) -> Vec<String> {
    if value == ONLINE || value == ANYWHERE {
        return vec![value.to_owned()];
    }
    let keys: Vec<String> = if let Some(code) = province_code_of_key(value) {
        let mut keys = vec![value.to_owned()];
        keys.extend(hubs_in_province(code).into_iter().map(str::to_owned));
        keys
    } else if let Some(area) = cover_area(value) {
        let mut keys = cover_area_filter_keys(value);
        keys.extend(
            hub_province(area.city)
                .and_then(province_key_of)
                .map(str::to_owned),
        );
        keys
    } else {
        return vec![value.to_owned()];
    };
    let mut out: Vec<String> = Vec::with_capacity(keys.len() + 1);
    for key in keys.into_iter().chain([ANYWHERE.to_owned()]) {
        if !out.contains(&key) {
            out.push(key);
        }
    }
    out
}

/// The city level of a teach-area list (the `preferredCities` mirror).
pub fn mirror_cities(teach_areas: &[String]) -> Vec<String> {
    let set: Vec<&str> = teach_areas
        .iter()
        .map(|k| city_of_district(k).unwrap_or(k))
        .collect();
    HUBS.iter()
        .copied()
        .chain([ANYWHERE, ONLINE])
        .filter(|k| set.contains(k))
        .map(str::to_owned)
        .collect()
}

/// A place's name: Vietnamese for `vi`, English for every other language; an unknown key as it is.
pub fn place_label<'a>(key: &'a str, lang: &str) -> &'a str {
    let vi = lang == "vi";
    let pick = |vn: &'static str, en: &'static str| if vi { vn } else { en };
    if key == ONLINE {
        return pick("Trực tuyến", "Online");
    }
    if key == ANYWHERE {
        return pick("Bất kỳ đâu tại Việt Nam", "Anywhere in Vietnam");
    }
    if let Some(hub) = TABLES.cover_cities.iter().find(|c| c.key == key) {
        return pick(hub.vi, hub.en);
    }
    if let Some(d) = district(key) {
        return pick(d.vi, d.en);
    }
    if let Some(p) = province_by_key(key) {
        return pick(p.name, p.name_en);
    }
    key
}

/// A province code's name, any of the 34; empty for an unknown code.
pub fn province_name(code: &str, lang: &str) -> &'static str {
    TABLES
        .provinces
        .iter()
        .find(|p| p.code == code)
        .map_or("", |p| if lang == "vi" { p.name } else { p.name_en })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(v: &Value) -> &str {
        v.as_str().unwrap_or_default()
    }

    fn strings(v: &Value) -> Vec<String> {
        serde_json::from_value(v.clone()).unwrap()
    }

    fn check(line: &str) -> String {
        let case: Value = serde_json::from_str(line).unwrap();
        let (f, input, want) = (text(&case["f"]), &case["in"], &case["out"]);
        let s_in = if input.get("s").is_some() {
            &input["s"]
        } else {
            input
        };
        let jobs = s_in.get("jobTypes").map(strings).unwrap_or_default();
        let s = PlaceSituation {
            lives_in: LivesIn::parse(text(&s_in["livesIn"])),
            current_city: text(&s_in["currentCity"]),
            current_province: text(&s_in["currentProvince"]),
            job_types: &jobs,
        };
        let k = text(input);
        let got = match f {
            "constants" => json!({
                "hubs": HUBS,
                "hubProvince": HUBS.map(hub_province),
                "provincePlaces": PROVINCE_PLACES.iter().map(|p| [p.key.as_str(), p.code, p.name, p.name_en]).collect::<Vec<_>>(),
                "hcmc": *HCMC_DISTRICT_KEYS,
                "hanoi": *HANOI_DISTRICT_KEYS,
                "districtCities": *DISTRICT_CITIES,
                "placeKeys": *PLACE_KEYS,
                "cityProvince": *CITY_PROVINCE,
                "towns": TOWN_ALIASES.iter().map(|t| [t.name, t.name_en, t.to]).collect::<Vec<_>>(),
                "max": MAX_TEACH_AREAS,
            }),
            "key" => json!([
                is_hub(k),
                is_hcmc_district(k),
                is_hanoi_district(k),
                is_city_district(k),
                is_place_key(k),
                is_pickable_province(k),
                city_of_district(k),
                province_code_of_key(k),
                province_key_of(k),
                hubs_in_province(k),
                province_of_place(k),
                district_keys_of(k),
            ]),
            "filter" => {
                let cover = strings(&want["cover"]);
                json!({ "cover": want["cover"], "out": work_in_filter_keys_with(k, |_| cover) })
            }
            "label" => {
                let langs = ["en", "vi", "ko", "VI", "vi-VN", ""];
                let labels = langs.iter().map(|l| place_label(k, l));
                let names = langs.iter().map(|l| province_name(k, l));
                json!(labels.chain(names).collect::<Vec<_>>())
            }
            "sit" => json!([
                home_province(&s),
                home_area_keys(&s),
                relocation_allowed(&s),
                other_city_keys(&s),
                home_has_cover(&s),
            ]),
            "norm" => json!(normalize_teach_areas(&input["raw"], &s)),
            "reach" => {
                let areas = strings(&input["areas"]);
                json!([cover_reach_of(&s, &areas), mirror_cities(&areas)])
            }
            other => panic!("unknown case {other}"),
        };
        assert_eq!(&got, want, "{line}");
        f.to_owned()
    }

    /// Recorded by `oracle/cases.ts` from the TypeScript.
    #[test]
    fn answers_as_the_typescript() {
        let recorded = include_str!("../tests/fixtures/shared-lib_teachers-6.jsonl");
        // The full recording, unpacked, when a path is given.
        let full = std::env::var("ENO_TEACHER_PLACES_CASES")
            .ok()
            .map(|path| std::fs::read_to_string(path).unwrap());
        let text = full.as_deref().unwrap_or(recorded);
        let kinds: Vec<String> = text.lines().map(check).collect();
        for kind in [
            "constants",
            "key",
            "filter",
            "label",
            "sit",
            "norm",
            "reach",
        ] {
            assert!(kinds.iter().any(|k| k == kind), "no {kind} case");
        }
        println!("{} cases", kinds.len());
    }

    #[test]
    fn the_tables_are_read() {
        let tables = read_tables().unwrap();
        assert_eq!((tables.provinces.len(), tables.cover_areas.len()), (34, 48));
        assert!(tables.cover_cities.iter().map(|c| c.key).eq(HUBS));
        assert_eq!((PLACE_KEYS.len(), PROVINCE_PLACES.len()), (77, 27));
    }

    #[test]
    fn the_filter_keys_with_the_real_cover_areas() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_teachers-6.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            if case["f"] == "filter" {
                let k = text(&case["in"]);
                let cover = crate::teachers_cover::cover_area_filter_keys(k);
                assert_eq!(json!(cover), case["out"]["cover"], "{k}");
                assert_eq!(json!(work_in_filter_keys(k)), case["out"]["out"], "{k}");
                seen += 1;
            }
        }
        assert!(seen > 40, "{seen}");
    }
}
