//! Expected values were recorded from the TypeScript (`oracle/record.ts` of this unit). `PROJECTION_FULL=<dir>` runs the
//! whole recording, unpacked there, instead of the committed head of it.
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};

use super::*;

fn lines(name: &str, fixture: &str) -> Vec<Value> {
    let text = match std::env::var("PROJECTION_FULL") {
        Ok(dir) => std::fs::read_to_string(format!("{dir}/{name}")).unwrap(),
        Err(_) => fixture.to_owned(),
    };
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// The recorded base input with the case's differences laid over it.
fn input(patch: &Value) -> TeacherInput {
    let mut base: Value =
        serde_json::from_str(include_str!("../tests/fixtures/projection_base.json")).unwrap();
    let map = base.as_object_mut().unwrap();
    for (k, v) in patch.as_object().unwrap() {
        map.insert(k.clone(), v.clone());
    }
    serde_json::from_value(base).unwrap()
}

#[test]
fn the_districts_are_read() {
    assert_eq!(DISTRICTS.len(), 25);
    assert!(district_by_key("all").is_none());
    assert_eq!(district_by_key("thu-duc").unwrap().name, "TP Thủ Đức");
}

#[test]
fn home_as_in_typescript() {
    let cases = lines(
        "home.jsonl",
        include_str!("../tests/fixtures/projection_home.jsonl"),
    );
    for case in &cases {
        let h = teacher_home(&input(&case["t"]));
        assert_eq!(
            json!([h.city, h.district, h.location]),
            case["home"],
            "{case}"
        );
    }
    assert!(cases.len() > 200, "{}", cases.len());
}

#[test]
fn cover_and_native_tokens_as_in_typescript() {
    let cases = lines(
        "strip.jsonl",
        include_str!("../tests/fixtures/projection_strip.jsonl"),
    );
    for case in &cases {
        let (f, s) = (case["f"].as_str(), case["s"].as_str());
        let out = without_cover_facets(f, s);
        assert_eq!(
            json!([out.facet_tokens, out.search_text]),
            case["out"],
            "{case}"
        );
        let native = [
            None,
            Some(NativeFacet::Native),
            Some(NativeFacet::NonNative),
        ]
        .map(|v| with_native_facet(f, v));
        assert_eq!(json!(native), case["n"], "{case}");
    }
    assert!(cases.len() > 200, "{}", cases.len());
}

#[test]
fn projection_and_mirrors_as_in_typescript() {
    let cases = lines(
        "full.jsonl",
        include_str!("../tests/fixtures/projection_full.jsonl"),
    );
    for case in &cases {
        let t = input(&case["t"]);
        let category = CategoryNames {
            name: case["cat"][0].as_str().unwrap(),
            name_vi: case["cat"][1].as_str(),
        };
        let p = teacher_listing_projection(&t, category);
        let salary = &case["p"][5];
        assert_eq!(p.salary_m, salary.as_f64(), "{case}");
        let got = json!([
            p.title,
            p.description,
            p.subcategory_slug,
            p.facet_tokens,
            p.search_text,
            salary,
            p.home.city,
            p.home.district,
            p.home.location
        ]);
        assert_eq!(got, case["p"], "{case}");
        let stored = case["stored"].as_i64().map(|y| i32::try_from(y).unwrap());
        let m = teacher_mirrors(&t, stored);
        let got = json!({
            "preferredCities": m.preferred_cities,
            "openToOnline": m.open_to_online,
            "coverAreas": m.cover_areas,
            "nativeSpeaker": m.native_speaker,
            "yearsExperience": m.years_experience,
            "currentDistrict": m.current_district,
        });
        assert_eq!(got, case["m"], "{case}");
    }
    assert!(cases.len() > 40, "{}", cases.len());
}

#[test]
fn a_stored_row_as_in_typescript() {
    let cases = lines(
        "rows.jsonl",
        include_str!("../tests/fixtures/projection_rows.jsonl"),
    );
    for case in &cases {
        let want: TeacherInput = serde_json::from_value(case["out"].clone()).unwrap();
        assert!(teacher_input_of_row(&case["row"]) == want, "{case}");
    }
    assert!(cases.len() > 20, "{}", cases.len());
}
