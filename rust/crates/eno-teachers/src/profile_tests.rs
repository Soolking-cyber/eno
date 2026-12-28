//! Expected values are TypeScript's (`fleet/w/shared-lib_teachers-7/oracle/x.ts`). `PROFILE_FULL=<file>` runs a full recording.

use std::fmt::Write as _;

use js_compat::json::{mend_surrogates, parse, stringify};

use super::*;

const FIXTURES: [&str; 3] = [
    include_str!("../tests/fixtures/profile_cases_1.jsonl"),
    include_str!("../tests/fixtures/profile_cases_2.jsonl"),
    include_str!("../tests/fixtures/profile_cases_3.jsonl"),
];
const SMALL: &str = include_str!("../tests/fixtures/profile_small.jsonl");

fn read(line: &str) -> Value {
    parse(&mend_surrogates(line)).unwrap_or_default()
}

/// The column as `buildFacetTokens` writes it (another unit's function).
fn join(facets: &[(&str, &[&str])]) -> Option<String> {
    let mut seen: Vec<String> = Vec::new();
    for (key, values) in facets {
        for value in *values {
            let pair = format!("{key}:{value}");
            let safe = value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-');
            if !value.is_empty() && safe && !seen.contains(&pair) {
                seen.push(pair);
            }
        }
    }
    let mut out = String::new();
    for pair in &seen {
        let _ = write!(out, "|{pair}");
    }
    (!seen.is_empty()).then(|| out + "|")
}

/// Compares as JSON text, so that key order counts.
#[track_caller]
fn same<T: Serialize + ?Sized>(got: &T, want: &Value, what: &str, line: usize) {
    assert_eq!(
        stringify(got).unwrap_or_default(),
        stringify(want).unwrap_or_default(),
        "{what}, line {line}"
    );
}

fn input(v: &Value) -> TeacherInput {
    serde_json::from_value(v.clone()).unwrap_or_default()
}

fn run(recording: &str) -> usize {
    let mut lines = recording.lines().enumerate();
    let year = lines.next().map_or(Value::Null, |(_, l)| read(l));
    let year = year["year"].as_i64().and_then(|y| i32::try_from(y).ok());
    let year = year.unwrap_or_default();
    let mut count = 0;
    for (at, line) in lines {
        let c = read(line);
        count += 1;
        let body = &c["in"];
        // The district key is another unit's work: the stub answers as TypeScript did for this case.
        let district = |v: &Value| {
            if v.is_string() {
                c["district"].as_str().unwrap_or_default().to_owned()
            } else {
                String::new()
            }
        };
        assert_eq!(
            is_legacy_teacher_body(body),
            c["legacy"] == true,
            "legacy {at}"
        );
        if !c["fromLegacy"].is_null() {
            let empty = Map::new();
            let got = from_legacy_with(body.as_object().unwrap_or(&empty), district);
            same(&got, &c["fromLegacy"], "fromLegacy", at);
        }
        same(&normalize_cover_fields(body), &c["cover"], "cover", at);
        let n = normalize_with(body, district);
        same(&n, &c["n"], "normalize", at);
        // `save`, `raw` and `next` are recorded as what differs from `n`.
        let over = |key: &str| {
            let mut whole = c["n"].as_object().cloned().unwrap_or_default();
            whole.extend(c[key].as_object().cloned().unwrap_or_default());
            Value::Object(whole)
        };
        same(&normalize_for_save(&n), &over("save"), "save", at);

        let t = input(&over("raw"));
        same(&t, &over("raw"), "raw", at);
        let steps: Vec<Step> = serde_json::from_value(c["steps"].clone()).unwrap_or_default();
        let masked = |_: &str| c["masked"] == true;
        let errors = validate_with(&t, &steps, year, masked);
        same(&errors, &c["errors"], "errors", at);
        let (goal, other) = split_goal_errors(errors);
        same(&goal, &c["split"]["goal"], "goal errors", at);
        same(&other, &c["split"]["other"], "other errors", at);
        let mut visible: Vec<&str> = visible_fields(&t).into_iter().collect();
        visible.sort_unstable();
        same(&visible, &c["visible"], "visible", at);
        let rail = teacher_steps(&t, c["rail"] == serde_json::json!(["plans"]));
        same(&rail, &c["rail"], "rail", at);
        assert_eq!(where_skipped(&t), c["skipped"] == true, "skipped {at}");
        assert_eq!(has_teaching_goal(&t), c["goal"] == true, "goal {at}");
        assert_eq!(cover_is_public(&t), c["pub"] == true, "public {at}");
        assert_eq!(
            english_medium(&t.subjects),
            c["english"] == true,
            "english {at}"
        );
        same(&teacher_free_text_fields(&t), &c["texts"], "texts", at);
        same(teacher_subcategory(&t.subjects), &c["sub"], "sub", at);
        same(&facet_tokens_with(&t, join), &c["tokens"], "tokens", at);
        same(&teacher_card_price(&t), &c["price"], "price", at);
        let s = &c["saved"];
        let jobs: Vec<String> = serde_json::from_value(s["jobTypes"].clone()).unwrap_or_default();
        let price = teacher_card_price_from_saved(
            &jobs,
            s["expectedSalaryM"].as_f64(),
            s["coverOpen"] == true,
            s["coverRateVnd"].as_f64(),
        );
        same(&price, &c["savedPrice"], "saved price", at);
        let desc = teacher_listing_description(&t.headline, &t.bio);
        same(&desc, &c["desc"], "description", at);
        let stored: Option<PhoneWaiverBase> =
            serde_json::from_value(c["stored"].clone()).unwrap_or_default();
        let waived = phone_waived(stored.as_ref(), &input(&over("next")), c["hides"] == true);
        assert_eq!(waived, c["waived"] == true, "waived {at}");
    }
    count
}

#[test]
fn recorded_cases_answer_as_typescript() {
    for f in FIXTURES {
        assert!(run(f) > 14);
    }
}

#[test]
#[ignore = "needs PROFILE_FULL, the unpacked full recording"]
fn full_recording_when_named() {
    let path = std::env::var("PROFILE_FULL").unwrap_or_default();
    let count = run(&std::fs::read_to_string(path).unwrap_or_default());
    println!("PROFILE_FULL cases: {count}");
    assert!(count > 1000);
}

#[test]
fn small_functions_and_tables_answer_as_typescript() {
    let mut pairs = 0;
    for (at, line) in SMALL.lines().enumerate() {
        let c = read(line);
        if let Some(v) = c[0].as_str() {
            pairs += 1;
            assert_eq!(typed_month(v), c[1].as_str().unwrap_or_default(), "{at}");
            let p = c[2].as_str().unwrap_or_default();
            assert_eq!(is_teacher_phone(p), c[3] == true, "phone {at}");
        } else if let Some(y) = c["y"].as_str() {
            assert_eq!(Value::from(experience_bucket(from_text(y))), c["b"]);
        } else if let Some(k) = c["k"].as_str() {
            let got: Vec<&str> = teacher_options(k)
                .iter()
                .map(|o| o.value.as_str())
                .collect();
            same(&got, &c["o"], k, at);
        } else {
            same(
                &input(&c["empty"]),
                &stringify_value(&EMPTY_TEACHER),
                "empty",
                at,
            );
            assert_eq!(input(&c["empty"]), EMPTY_TEACHER);
            for (step, fields) in TEACHER_STEP_FIELDS {
                let name = serde_json::to_value(step).unwrap_or_default();
                same(
                    &fields,
                    &c["fields"][name.as_str().unwrap_or_default()],
                    "fields",
                    at,
                );
            }
            for (band, floor) in BAND_FLOOR {
                assert_eq!(c["floor"][band], Value::from(floor));
                assert_eq!(experience_bucket(f64::from(floor)), band);
            }
            assert_eq!(c["limits"]["maxSalaryM"], Value::from(150));
            assert_eq!(c["limits"]["yearMin"], Value::from(LIMITS.year_min));
            for (hub, province) in CITY_PROVINCE.iter() {
                assert_eq!(c["city"][hub], Value::from(*province));
            }
        }
    }
    assert!(pairs > 500);
}

fn stringify_value(t: &TeacherInput) -> Value {
    read(&stringify(t).unwrap_or_default())
}

#[test]
fn a_district_is_asked_only_for_text() {
    let slug = |s: &str| {
        if s == "Quận 7" {
            "d7".into()
        } else {
            s.into()
        }
    };
    let curated = |s: &str| s == "d7";
    let key = |v: Value| legacy_district_key_with(&v, slug, curated);
    assert_eq!(key("  Quận 7 ".into()), "d7");
    assert_eq!(key("nowhere".into()), "");
    assert_eq!(key("  ".into()), "");
    assert_eq!(key(Value::from(7)), "");
}

#[test]
fn ai_matching_needs_the_current_notice() {
    assert!(ai_match_consented(true, Some("2026-10-08"), false, None));
    assert!(ai_match_consented(false, None, true, Some("2026-10-08")));
    assert!(!ai_match_consented(true, None, true, Some("2026-10-01")));
    assert!(!ai_match_consented(
        false,
        Some("2026-10-08"),
        false,
        Some("2026-10-08")
    ));
}

/// The public forms, with the other units' functions behind them.
#[test]
fn public_forms_reach_the_other_units() {
    let t = normalize_teacher_input(&serde_json::json!({
        "currentCity": "ho-chi-minh-city", "currentDistrict": "Quận 7", "fullName": "gi***"
    }));
    assert_eq!(t.current_district_key, "d7");
    let errors = validate_teacher_input(&t, &[Step::About], 2026);
    assert_eq!(errors.get("fullName"), Some("real_name"));
    assert_eq!(
        teacher_facet_tokens(&normalize_teacher_input(
            &serde_json::json!({ "teachAreas": ["online"] })
        )),
        Some("|workIn:online|jobType:online|".into())
    );
}
