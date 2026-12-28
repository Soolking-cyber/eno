//! Expected values are TypeScript's (`oracle/pure.ts`). `IMPORT_FULL=<file>` runs a full recording.
#![allow(clippy::unwrap_used)]

use std::cell::{Cell, RefCell};

use js_compat::json::{parse, stringify};

use super::*;

const MAPS: [&str; 4] = [
    include_str!("../tests/fixtures/shared-lib_teachers-3-map-1.jsonl"),
    include_str!("../tests/fixtures/shared-lib_teachers-3-map-2.jsonl"),
    include_str!("../tests/fixtures/shared-lib_teachers-3-map-3.jsonl"),
    include_str!("../tests/fixtures/shared-lib_teachers-3-map-4.jsonl"),
];
const REST: [&str; 3] = [
    include_str!("../tests/fixtures/shared-lib_teachers-3-rest-1.jsonl"),
    include_str!("../tests/fixtures/shared-lib_teachers-3-rest-2.jsonl"),
    include_str!("../tests/fixtures/shared-lib_teachers-3-rest-3.jsonl"),
];

/// As JSON text, so that the order of the keys counts.
#[track_caller]
fn same<T: Serialize + ?Sized>(got: &T, want: &Value, line: &str) {
    assert_eq!(stringify(got).unwrap(), stringify(want).unwrap(), "{line}");
}

fn at(ms: &Value) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(ms.as_i64().unwrap().div_euclid(1000)).unwrap()
}

/// With the answers of the two functions of other units as TypeScript's gave them, and no other question asked of them.
fn map_case(case: &Value, line: &str) {
    let refused: HashSet<(String, String)> =
        serde_json::from_value(case["refused"].clone()).unwrap();
    let phones: Vec<(String, Option<String>)> =
        serde_json::from_value(case["phones"].clone()).unwrap();
    let asked = RefCell::new(HashSet::new());
    let dialled = Cell::new(0);
    let got = map_with(
        &case["in"],
        at(&case["now"]),
        &|text, field| {
            let question = (field.as_str().to_owned(), text.to_owned());
            let answer = refused.contains(&question);
            asked.borrow_mut().insert(question);
            answer
        },
        &|text| {
            dialled.set(dialled.get() + 1);
            assert_eq!(text, phones[0].0, "{line}");
            phones[0].1.clone()
        },
    );
    same(&got, &case["out"], line);
    let asked = asked.into_inner();
    assert_eq!(
        asked.len(),
        case["asked"].as_u64().unwrap() as usize,
        "{line}"
    );
    assert!(refused.is_subset(&asked), "{line}");
    assert_eq!(dialled.get(), phones.len(), "{line}");
}

/// The screen `own` of the recording.
fn own_screen(text: &str) -> bool {
    text.contains('x') || text.chars().filter(char::is_ascii_digit).count() >= 7
}

fn band(case: &Value) -> Option<&'static str> {
    let jobs: Vec<(String, String)> = serde_json::from_value(case["in"][0].clone()).unwrap();
    let jobs: Vec<ExperienceEntry> = jobs
        .into_iter()
        .map(|(from, to)| ExperienceEntry {
            from,
            to,
            ..ExperienceEntry::default()
        })
        .collect();
    let reader = Reader {
        rules: RULES.as_ref().unwrap(),
        year: 2026,
        month: "2026-10".to_owned(),
        refused: &|_, _| false,
        phone_number: &|_| None,
    };
    reader.teaching_band(&jobs, case["in"].get(1))
}

/// The number of cases of this file in a recording.
fn run(recording: &str) -> usize {
    let mut count = 0;
    for line in recording.lines() {
        let case = parse(line).unwrap();
        let (text, want) = (&case["in"], &case["out"]);
        match case["f"].as_str().unwrap() {
            "map" => map_case(&case, line),
            "bio" => same(
                &publishable_bio(text.as_str().unwrap(), own_screen),
                want,
                line,
            ),
            "lang" => same(
                &match_language(text.as_str().unwrap()).map(|l| l.code),
                want,
                line,
            ),
            "band" => same(&band(&case), want, line),
            "constants" => {
                same(&IMPORT_FIELDS, &want["fields"], line);
                same(&*IMPORT_SUBJECTS, &want["subjects"], line);
                same(&*IMPORT_CERT_TYPES, &want["certs"], line);
                same(&IMPORT_DEGREE_LEVELS, &want["degrees"], line);
                same(&IMPORT_AGE_GROUPS, &want["ages"], line);
            }
            _ => continue,
        }
        count += 1;
    }
    count
}

#[test]
fn a_cv_becomes_the_answers_of_the_typescript() {
    assert!(RULES.is_some());
    assert_eq!(MAPS.map(run).iter().sum::<usize>(), 482);
}

#[test]
fn bios_languages_and_bands_as_in_typescript() {
    assert!(REST.map(run).iter().sum::<usize>() > 600);
}

#[test]
#[ignore = "needs IMPORT_FULL, the unpacked full recording"]
fn a_full_recording() {
    let file = std::env::var("IMPORT_FULL").unwrap();
    assert!(run(&std::fs::read_to_string(file).unwrap()) > 41_000);
}

/// The whole way, with the screens of the other units: every recorded case again.
#[test]
fn with_the_screens_of_publish() {
    for line in MAPS.iter().flat_map(|m| m.lines()) {
        let case = parse(line).unwrap();
        let got = map_teacher_import(&case["in"], at(&case["now"]));
        same(&got, &case["out"], line);
    }
}
