//! Against what `src/lib/rent-index.ts` answered (`fleet` oracle `pure.ts`).
#![allow(clippy::unwrap_used)] // a test that cannot read its recording fails

use std::collections::HashMap;

use js_compat::json;
use serde_json::{Value, json};

use super::*;

/// Every recorded line of `name_1.jsonl`, `name_2.jsonl`, …; `RENT_FIXTURES` names another folder.
fn lines(name: &str) -> Vec<Value> {
    let folder = std::env::var("RENT_FIXTURES")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures").to_owned());
    let all: Vec<Value> = (1..)
        .map_while(|part| std::fs::read_to_string(format!("{folder}/{name}_{part}.jsonl")).ok())
        .flat_map(|text| {
            text.lines()
                .map(|line| json::parse(line).unwrap())
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(!all.is_empty(), "no recording {name}");
    all
}

fn text_of<T: serde::Serialize + ?Sized>(value: &T) -> String {
    json::stringify(value).unwrap()
}

fn partners() -> HashMap<String, String> {
    [
        ("p-empty", ""),
        ("p-z", "Zed Homes"),
        ("p-a", "abc"),
        ("p-hi", "\u{FF21}gency"),
        ("p-astral", "\u{1F3E0} Homes"),
        ("nhatot-import-seller-0001", "Not used"),
    ]
    .map(|(a, b)| (a.to_owned(), b.to_owned()))
    .into()
}

fn band(value: Option<ApartmentBand>) -> Value {
    json!(value.map(ApartmentBand::as_str))
}

#[test]
fn every_recorded_call() {
    let partners = partners();
    for case in lines("rent_index_calls") {
        let args = case["args"].as_array().unwrap();
        let number = |i: usize| args[i].as_f64().unwrap();
        let string = |i: usize| args[i].as_str();
        let ids = || {
            args[0]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
        };
        let got = match case["f"].as_str().unwrap() {
            "bedroomCount" => json!(bedroom_count(string(0))),
            "apartmentType" => json!(apartment_type(string(0))),
            "apartmentBand" => band(apartment_band(args[0].as_f64(), string(1))),
            "sharePercent" => match share_percent(number(0), number(1)) {
                Some(SharePct::Pct(p)) => json!(p),
                Some(SharePct::Under1) => json!("under1"),
                Some(SharePct::Over99) => json!("over99"),
                None => Value::Null,
            },
            "isMonthlyRent" => json!(is_monthly_rent(string(0), string(1).unwrap())),
            "roundForDisplay" => json!(round_for_display(number(0))),
            "quantile" => {
                let sorted: Vec<f64> = args[0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_f64().unwrap())
                    .collect();
                json!(quantile(&sorted, number(1)))
            }
            "rentSources" => json!(rent_sources(ids(), &partners)),
            "sourceShares" => json!(source_shares(ids(), &partners)),
            "csvField" => json!(csv_field(match &args[0] {
                Value::Null => CsvValue::Null,
                Value::String(s) => CsvValue::Text(s),
                other => CsvValue::Num(other.as_f64().unwrap()),
            })),
            other => unreachable!("{other}"),
        };
        assert_eq!(text_of(&got), text_of(&case["got"]), "{case}");
    }
}

fn check_index(case: &Value) {
    let rows: Vec<RentRow> = serde_json::from_value(case["rows"].clone()).unwrap();
    let photos: HashMap<String, Vec<String>> =
        serde_json::from_value(case["photos"].clone()).unwrap();
    let index = compute_rent_index(&rows, &photos, case["now"].as_f64().unwrap(), &partners());
    assert_eq!(text_of(&index), case["index"].as_str().unwrap());
    assert_eq!(rent_index_csv(&index), case["csv"].as_str().unwrap());
    assert_eq!(json!(dedupe_candidate_ids(&rows)), case["candidates"]);
    let kept: RentIndex = serde_json::from_str(&text_of(&index)).unwrap();
    assert_eq!(kept, index);
}

/// Rows with no district and no photograph: nothing of another unit runs.
#[test]
fn indexes_without_a_district() {
    lines("rent_index_alone").iter().for_each(check_index);
}

#[test]
fn indexes_with_districts_and_photographs() {
    lines("rent_index_joined").iter().for_each(check_index);
}

#[test]
fn every_recorded_district() {
    for case in lines("rent_index_districts") {
        let got = assign_district(case["args"][0].as_str());
        assert_eq!(json!(got), case["got"], "{case}");
    }
}

#[test]
fn the_download_of_a_kept_snapshot() {
    for case in lines("rent_index_csv") {
        let index: RentIndex = serde_json::from_str(case["index"].as_str().unwrap()).unwrap();
        assert_eq!(rent_index_csv(&index), case["csv"].as_str().unwrap());
    }
}

/// A snapshot taken before the shares existed.
#[test]
fn a_snapshot_without_shares() {
    let mut old = lines("rent_index_csv").remove(0)["index"]
        .as_str()
        .map(|t| json::parse(t).unwrap())
        .unwrap();
    old.as_object_mut().unwrap().remove("sourceShares");
    let index: RentIndex = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(index.source_shares, None);
    assert_eq!(text_of(&index), text_of(&old));
}

#[test]
fn the_list_of_districts_reads() {
    let slugs: Vec<&str> = CURATED.iter().map(|d| d.slug.as_str()).collect();
    assert_eq!(slugs.len(), 24);
    assert_eq!(slugs[..3], ["thu-duc", "d1", "d2"]);
    assert_eq!(slugs[23], "nha-be");
}

#[test]
fn one_photograph_matches_once() {
    let (near_zero, ones) = (0b11_u64, u64::MAX);
    assert_eq!(matched_shots(&[0, near_zero, ones], &[0]), 1);
    assert!(!same_unit_by_photos(
        &[0, ones],
        &[0, 0x0f0f_0f0f_0f0f_0f0f]
    ));
    assert!(same_unit_by_photos(&[0, ones, 7], &[0, ones]));
    assert!(near(0, 0x3ff) && !near(0, 0x7ff));
}
