//! The cases come from `oracle/gates.ts`, which runs the TypeScript functions.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::collections::HashMap;
use std::sync::LazyLock;

use serde_json::{Value, json};

use super::*;
use crate::job_dms_facts::tests::{from, recorded, schedule, time};

/// The first line has a teacher, the second a job, the third what `languageNames` makes of the teachers' languages. A case names only
/// what differs from those.
static CASES: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let small = include_str!("../tests/fixtures/job_dms_gates.jsonl");
    recorded("job_dms_gates", small)
});

/// The extraction is the file of another unit, so its answers are recorded too.
fn names(raw: &str) -> Vec<String> {
    static NAMES: LazyLock<HashMap<String, Vec<String>>> = LazyLock::new(|| from(&CASES[2]));
    NAMES[raw].clone()
}

fn with(base: &Value, changes: &Value) -> Value {
    let mut out = base.clone();
    for (key, value) in changes.as_object().unwrap() {
        out[key] = if key == "requirements" {
            with(&base[key], value)
        } else {
            value.clone()
        };
    }
    out
}

fn job(v: &Value) -> MatchJob {
    let (pay, r) = (&v["pay"], &v["requirements"]);
    MatchJob {
        key: from(&v["key"]),
        kind: from(&v["kind"]),
        employment: from(&v["employment"]),
        places: from(&v["places"]),
        pay: (!pay.is_null()).then(|| Pay {
            min: from(&pay["min"]),
            max: from(&pay["max"]),
            unit: from(&pay["unit"]),
            text: String::new(),
        }),
        schedule: schedule(&v["schedule"]),
        age_groups: from(&v["ageGroups"]),
        subjects: from(&v["subjects"]),
        languages: from(&v["languages"]),
        requirements: Requirements {
            native: from(&r["native"]),
            degree: from(&r["degree"]),
            tefl: from(&r["tefl"]),
            min_years: from(&r["minYears"]),
            proficiency: from(&r["proficiency"]),
            in_vietnam: from(&r["inVietnam"]),
            abroad_ok: from(&r["abroadOk"]),
        },
        posted_at: time(&v["postedAt"]),
        audience: from(&v["audience"]),
    }
}

#[test]
fn as_the_typescript_fits() {
    let mut seen = 0;
    for case in CASES.iter().skip(3) {
        let at = |i: usize| &case[i];
        match at(0).as_str().unwrap() {
            "places" => {
                let places: Vec<String> = from(at(1));
                assert_eq!(json!(specific_places(&places)), *at(2), "{case}");
            }
            "today" => assert_eq!(vn_today(time(at(1))), *at(2), "{case}"),
            _ => {
                let teacher = from(&with(&CASES[0], at(1)));
                let job = job(&with(&CASES[1], at(2)));
                let got = fit_with(&teacher, &job, time(at(3)), names);
                let got = json!([got.ok, got.score, got.reasons, got.notes, got.blocker]);
                assert_eq!(got, json!([at(4), at(5), at(6), at(7), at(8)]), "{case}");
            }
        }
        seen += 1;
    }
    assert!(seen > 100, "{seen}");
}
