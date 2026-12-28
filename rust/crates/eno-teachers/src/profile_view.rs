//! `src/lib/teachers/profile-view.ts`; unit `shared:lib/teachers#6`, note `shared-lib_teachers-6.md`.
//!
//! The place lines of a public teacher profile, and the start day. The three exports only the browser calls
//! (`availableMonthLabel`, `startHasBegun`, `msUntilStart`) stay in TypeScript.

use eno_base::teachers_places::{
    HCMC, HUBS, LivesIn, ONLINE, PlaceSituation, home_area_keys, is_hcmc_district, is_hub,
    is_pickable_province, is_place_key, place_label, province_name,
};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicSituation {
    pub lives_in: Option<LivesIn>,
    pub current_city: String,
    pub current_district_key: String,
    pub current_province: String,
    pub teach_areas: Vec<String>,
}

impl PublicSituation {
    /// The part the place rules read. No job types: nothing here asks about moving.
    fn situation(&self) -> PlaceSituation<'_> {
        PlaceSituation {
            lives_in: self.lives_in,
            current_city: &self.current_city,
            current_province: &self.current_province,
            job_types: &[],
        }
    }
}

/// A stored row's situation columns: an unknown `livesIn` is unanswered, an unknown place key is dropped.
pub fn public_situation(
    lives_in: Option<&str>,
    city: Option<&str>,
    district: Option<&str>,
    province: Option<&str>,
    areas: Option<&[String]>,
) -> PublicSituation {
    PublicSituation {
        lives_in: lives_in.and_then(LivesIn::parse),
        current_city: city.unwrap_or_default().to_owned(),
        current_district_key: district.unwrap_or_default().to_owned(),
        current_province: province.unwrap_or_default().to_owned(),
        teach_areas: areas
            .unwrap_or_default()
            .iter()
            .filter(|k| is_place_key(k))
            .cloned()
            .collect(),
    }
}

/// Where the teacher lives: a place name, or abroad (with or without Online).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum LivesInLine {
    Place { place: String },
    Abroad { online: bool },
}

/// "Lives in …"; `None` when the answer does not hold together.
pub fn lives_in_line(t: &PublicSituation, lang: &str) -> Option<LivesInLine> {
    match t.lives_in? {
        LivesIn::City if is_hub(&t.current_city) => {
            let city = place_label(&t.current_city, lang);
            let district = &t.current_district_key;
            let place = if t.current_city == HCMC && is_hcmc_district(district) {
                format!("{}, {city}", place_label(district, lang))
            } else {
                city.to_owned()
            };
            Some(LivesInLine::Place { place })
        }
        LivesIn::Elsewhere if is_pickable_province(&t.current_province) => {
            Some(LivesInLine::Place {
                place: province_name(&t.current_province, lang).to_owned(),
            })
        }
        LivesIn::Abroad => Some(LivesInLine::Abroad {
            online: t.teach_areas.iter().any(|k| k == ONLINE),
        }),
        LivesIn::City | LivesIn::Elsewhere => None,
    }
}

/// `(canTeachIn, wouldMoveTo)`, both in the stored order.
pub fn teach_area_rows(t: &PublicSituation) -> (Vec<String>, Vec<String>) {
    let areas = t.teach_areas.iter().filter(|k| is_place_key(k)).cloned();
    if t.lives_in.is_none() {
        return (areas.collect(), Vec::new());
    }
    let home = home_area_keys(&t.situation());
    areas.partition(|k| k == ONLINE || home.contains(&k.as_str()))
}

/// The name of the JSON-LD `homeLocation` (and, with `vi`, of the Vietnamese title): the city or the province,
/// never the district, and nothing for a teacher abroad or unanswered.
pub fn home_location_name(t: &PublicSituation, vi: bool) -> Option<&'static str> {
    let lang = if vi { "vi" } else { "en" };
    let name = match t.lives_in? {
        LivesIn::City => {
            let hub = HUBS.iter().find(|h| **h == t.current_city)?;
            place_label(hub, lang)
        }
        LivesIn::Elsewhere if is_pickable_province(&t.current_province) => {
            province_name(&t.current_province, lang)
        }
        LivesIn::City | LivesIn::Elsewhere | LivesIn::Abroad => return None,
    };
    (!name.is_empty()).then_some(name)
}

/// The stored start as a day, `YYYY-MM-DD`; `None` for nothing or a non-date. A month alone is its first day.
/// A caller with a row's time passes `js_compat::date::to_iso_string`.
pub fn available_start(iso: &str) -> Option<String> {
    // `^(\d{4})-(0[1-9]|1[0-2])(?:-(0[1-9]|[12]\d|3[01]))?`: no end anchor, ASCII digits, no calendar check.
    let (year, rest) = iso.split_at_checked(4)?;
    if !year.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (month, rest) = rest.strip_prefix('-')?.split_at_checked(2)?;
    if !matches!(month.as_bytes(), [b'0', b'1'..=b'9'] | [b'1', b'0'..=b'2']) {
        return None;
    }
    let day = rest
        .strip_prefix('-')
        .and_then(|r| r.get(..2))
        .filter(|d| {
            matches!(
                d.as_bytes(),
                [b'0', b'1'..=b'9'] | [b'1' | b'2', b'0'..=b'9'] | [b'3', b'0' | b'1']
            )
        })
        .unwrap_or("01");
    Some(format!("{year}-{month}-{day}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn check(line: &str) -> bool {
        let case: Value = serde_json::from_str(line).unwrap();
        let (input, want) = (&case["in"], &case["out"]);
        if case["f"] == "start" {
            assert_eq!(
                &json!(available_start(input.as_str().unwrap())),
                want,
                "{line}"
            );
            return false;
        }
        let row = &input["row"];
        let areas: Option<Vec<String>> = serde_json::from_value(row["teachAreas"].clone()).unwrap();
        let t = public_situation(
            row["livesIn"].as_str(),
            row["currentCity"].as_str(),
            row["currentDistrictKey"].as_str(),
            row["currentProvince"].as_str(),
            areas.as_deref(),
        );
        let (can, would) = teach_area_rows(&t);
        let got = json!({
            "t": {
                "livesIn": t.lives_in,
                "currentCity": t.current_city,
                "currentDistrictKey": t.current_district_key,
                "currentProvince": t.current_province,
                "teachAreas": t.teach_areas,
            },
            "line": lives_in_line(&t, input["lang"].as_str().unwrap()),
            "rows": { "canTeachIn": can, "wouldMoveTo": would },
            "en": home_location_name(&t, false),
            "vi": home_location_name(&t, true),
        });
        assert_eq!(&got, want, "{line}");
        true
    }

    /// Recorded by `oracle/cases.ts` from the TypeScript.
    #[test]
    fn answers_as_the_typescript() {
        let recorded = include_str!("../tests/fixtures/shared-lib_teachers-6.jsonl");
        // The full recording, unpacked, when a path is given.
        let full = std::env::var("ENO_TEACHER_VIEW_CASES")
            .ok()
            .map(|path| std::fs::read_to_string(path).unwrap());
        let text = full.as_deref().unwrap_or(recorded);
        let views = text.lines().filter(|line| check(line)).count();
        let all = text.lines().count();
        assert!(views > 0 && all > views);
        println!("{all} cases");
    }

    /// The key order of the JSON the app route sends.
    #[test]
    fn a_line_is_serialised_kind_first() {
        let place = LivesInLine::Place {
            place: "Gia Lai".to_owned(),
        };
        assert_eq!(
            serde_json::to_string(&place).unwrap(),
            r#"{"kind":"place","place":"Gia Lai"}"#
        );
        assert_eq!(
            serde_json::to_string(&LivesInLine::Abroad { online: true }).unwrap(),
            r#"{"kind":"abroad","online":true}"#
        );
    }
}
