#![allow(clippy::unwrap_used)] // a test that cannot read its recording fails

use super::*;

fn lines(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap()
}

fn parsed(v: &Value, key: &str) -> Value {
    serde_json::from_str(text(v, key)).unwrap()
}

fn typed(v: Value) -> RefAggregate {
    serde_json::from_value(v).unwrap()
}

fn json_text<T: Serialize>(value: &T) -> String {
    js_json::stringify(value).unwrap()
}

#[test]
fn flags_days_and_freshness_as_typescript() {
    let mut n = 0;
    for v in lines(include_str!(
        "../tests/fixtures/shared-lib-46-reference-rules.jsonl"
    )) {
        match text(&v, "fn") {
            "enabled" => assert_eq!(
                rent_reference_enabled(v["in"].as_str()),
                v["out"] == true,
                "{v}"
            ),
            "days" => assert_eq!(
                Some(u64::from(stale_days(v["in"].as_str()))),
                v["out"].as_u64(),
                "{v}"
            ),
            "fresh" => {
                let got = reference_freshness(
                    v["in"][0].as_str().unwrap(),
                    v["in"][1].as_i64().unwrap(),
                    v["in"][2].as_u64().unwrap() as u32,
                );
                assert_eq!(json_text(&got), text(&v, "out"), "{v}");
            }
            _ => continue,
        }
        n += 1;
    }
    assert!(n > 80, "{n}");
}

#[test]
fn import_window_as_typescript() {
    let mut n = 0;
    for v in lines(include_str!(
        "../tests/fixtures/shared-lib-46-reference-rules.jsonl"
    )) {
        if text(&v, "fn") != "window" {
            continue;
        }
        let got = is_import_past_window(
            v["in"][0].as_str(),
            v["in"][1].as_i64(),
            v["in"][2].as_str().unwrap(),
            v["in"][3].as_i64().unwrap(),
        );
        assert_eq!(got, v["out"] == true, "{v}");
        n += 1;
    }
    assert!(n > 60, "{n}");
}

/// `JSON.stringify(verifyAggregate(a))`, or null where it throws.
fn verdict(a: &Value) -> Value {
    verify_aggregate(a).map_or(Value::Null, |problems| json!(problems))
}

#[test]
fn suppression_as_typescript() {
    let cases = lines(include_str!(
        "../tests/fixtures/shared-lib-46-reference-suppress.jsonl"
    ));
    assert!(cases.len() > 10);
    for v in cases {
        let before = parsed(&v, "a");
        assert_eq!(verdict(&before), v["problems"]);
        let mut agg = typed(before);
        suppress_small(&mut agg.city, &mut agg.districts);
        assert_eq!(json_text(&(&agg.city, &agg.districts)), text(&v, "out"));
    }
}

#[test]
fn digest_csv_figures_change_and_monitor_as_typescript() {
    let cases = lines(include_str!(
        "../tests/fixtures/shared-lib-46-reference-aggregate.jsonl"
    ));
    assert!(cases.len() > 5);
    let now = date::parse("2026-12-13T05:00:00Z").unwrap() as i64;
    for v in cases {
        let raw = parsed(&v, "a");
        assert_eq!(stable_stringify(&raw), text(&v, "stable"));
        assert_eq!(revision_of(&raw), text(&v, "revision"));
        assert_eq!(digest_of(&raw), text(&v, "digest"));
        let agg = typed(raw);
        assert_eq!(json_text(&agg), text(&v, "a"));
        assert_eq!(json_text(&agg.to_value()), text(&v, "a"));
        assert_eq!(reference_csv(&agg), text(&v, "csv"));
        assert_eq!(json_text(&derived_figures(&agg)), text(&v, "derived"));
        let prev = typed(parsed(&v, "prev"));
        assert_eq!(json_text(&describe_change(&prev, &agg)), text(&v, "change"));
        let seen = [
            monitor_reference(Some(&prev), Some(&agg), now, Some(45)),
            monitor_reference(Some(&agg), Some(&agg), now, Some(45)),
            monitor_reference(None, Some(&agg), now, None),
        ];
        assert_eq!(json_text(&seen), text(&v, "monitor"));
    }
}

#[test]
fn tampered_aggregates_as_typescript() {
    let mut threw = 0;
    let mut n = 0;
    for file in [
        include_str!("../tests/fixtures/shared-lib-46-reference-tamper-good.jsonl"),
        include_str!("../tests/fixtures/shared-lib-46-reference-tamper-lone.jsonl"),
    ] {
        for v in lines(file) {
            assert_eq!(verdict(&parsed(&v, "a")), v["out"], "{}", text(&v, "a"));
            threw += usize::from(v["out"].is_null());
            n += 1;
        }
    }
    assert!(n > 50 && threw > 5, "{n} {threw}");
}

#[test]
fn building_from_rows_as_typescript() {
    let cases = lines(include_str!(
        "../tests/fixtures/shared-lib-46-reference-build.jsonl"
    ));
    assert!(cases.len() > 6);
    for v in cases {
        let rows: Vec<RefInputRow> = serde_json::from_value(v["rows"].clone()).unwrap();
        let photos = serde_json::from_value(v["photos"].clone()).unwrap();
        let partners = serde_json::from_value(v["partners"].clone()).unwrap();
        let got = build_reference_aggregate(&rows, v["now"].as_i64().unwrap(), &photos, &partners);
        assert_eq!(json_text(&got), text(&v, "out"));
        assert_eq!(
            json!(verify_aggregate(&got.to_value()).unwrap()),
            v["verify"]
        );
        assert_eq!(digest_of(&got.to_value()), text(&v, "digest"));
    }
}
