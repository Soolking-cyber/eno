//! What `geo-boundary.ts` and `hcmc-ward-groups.ts` answer, recorded by `fleet` oracle `area-geo-1` (bun, the TypeScript itself),
//! against the functions the routes use. `ORACLE_FULL` names the whole recording, unpacked; without it the thinned copy is read.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use js_compat::json::{parse, stringify};
use serde_json::{Value, json};

use crate::{
    names::{Kind, Patterns, cache_key},
    outline::{area_of, count_points, pick, simplify},
    tables::Tables,
};

/// None where the TypeScript function threw.
fn answer(patterns: &Patterns, function: &str, args: &[Value]) -> Option<Value> {
    let text = |at: usize| args[at].as_str().unwrap();
    let kind = |at: usize| match text(at) {
        "ward" => Kind::Ward,
        _ => Kind::District,
    };
    Some(match function {
        "candidates" => json!(patterns.district_candidates(text(0), text(1))),
        "key" => json!(cache_key(kind(0), text(1), text(2))),
        "pick" => json!(pick(patterns, &args[0], kind(1), text(2), text(3)).ok()?),
        "simplify" => simplify(&args[0]).ok()?.unwrap_or(Value::Null),
        "area" => serde_json::to_value(area_of(&args[0])).unwrap(),
        "count" => json!(count_points(&args[0])),
        other => panic!("no such function: {other}"),
    })
}

#[test]
fn the_answers_are_those_of_the_typescript() {
    let full = std::env::var("ORACLE_FULL").ok();
    let text = match &full {
        Some(path) => std::fs::read_to_string(path).unwrap(),
        None => [
            include_str!("../tests/fixtures/area-geo-1-names.jsonl"),
            include_str!("../tests/fixtures/area-geo-1-pick.jsonl"),
            include_str!("../tests/fixtures/area-geo-1-geometry.jsonl"),
        ]
        .concat(),
    };
    let patterns = Patterns::new().unwrap();
    let mut compared = 0;
    let mut wrong: BTreeMap<String, (usize, Vec<String>)> = BTreeMap::new();
    for line in text.lines() {
        let case = parse(line).unwrap();
        let function = case["f"].as_str().unwrap();
        // The ward lists are compared in `eno-base`.
        if matches!(function, "ward" | "known" | "of") {
            continue;
        }
        let ours = answer(&patterns, function, case["a"].as_array().unwrap());
        let theirs = case.get("t").is_none().then(|| &case["o"]);
        let written = |value: &Value| stringify(value).unwrap();
        compared += 1;
        if ours.as_ref().map(written) != theirs.map(written) {
            let (count, seen) = wrong.entry(function.to_owned()).or_default();
            *count += 1;
            if seen.len() < 4 {
                let ours = ours.as_ref().map(written);
                seen.push(format!("{line}\n  ours: {ours:?}"));
            }
        }
    }
    println!("compared {compared}");
    assert!(compared > 400, "{compared}");
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_ward_headings_are_those_of_group_hcmc_wards() {
    let tables = Tables::new().unwrap();
    let hcmc = tables.provinces().next().unwrap();
    let ours: Vec<Value> = tables
        .wards_of(hcmc, true)
        .iter()
        .map(|one| {
            let (code, name, name_en) = one.ward;
            let (group, group_en) = one.group.unzip();
            json!([code, name, name_en, group, group_en])
        })
        .collect();
    let theirs: Vec<Value> = include_str!("../tests/fixtures/area-geo-1-hcmc.jsonl")
        .lines()
        .map(|line| parse(line).unwrap())
        .collect();
    assert_eq!(ours.len(), 168);
    assert_eq!(ours, theirs);
}
