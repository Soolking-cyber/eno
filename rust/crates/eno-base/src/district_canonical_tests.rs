//! `w/shared-lib-10/oracle/district.ts` recorded the TypeScript. `SHARED_LIB_10_FULL`: the folder with the unpacked `oracle/full/*.gz`.
#![allow(clippy::unwrap_used)]

use super::*;

#[derive(Deserialize)]
struct Name(
    String,
    String,
    String,
    Option<String>,
    String,
    bool,
    String,
    (Value, Value),
);

/// The TypeScript's row has the two labels side by side.
fn name(line: &str) -> Name {
    let row: Vec<Value> = serde_json::from_str(line).unwrap();
    let text = |i: usize| row[i].as_str().unwrap().to_owned();
    Name(
        text(0),
        text(1),
        text(2),
        row[3].as_str().map(str::to_owned),
        text(4),
        row[5] == true,
        text(6),
        (row[7].clone(), row[8].clone()),
    )
}

fn names(recording: &str) -> usize {
    let mut lines = recording.lines();
    let aliases: HashMap<String, String> = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(ALIASES.len(), aliases.len());
    for (alias, slug) in &aliases {
        assert_eq!(ALIASES.get(alias), Some(&slug.as_str()), "{alias}");
    }
    let label = |slug: &str, stored: Option<&str>| {
        let label = super::label(slug, stored);
        // The order of the keys too.
        serde_json::to_string(&label).unwrap()
    };
    let mut checked = 0;
    for line in lines {
        let Name(stored, slug, canonical, twin, link, curated, plain, labels) = name(line);
        assert_eq!(slugify(&stored), slug, "{line}");
        assert_eq!(canonical_district_slug(&stored), canonical, "{line}");
        assert_eq!(prefixed_twin(&stored), twin, "{line}");
        assert_eq!(link_slug(&stored), link, "{line}");
        assert_eq!(is_curated(&stored), curated, "{line}");
        assert_eq!(unaccent(&stored), plain, "{line}");
        assert_eq!(label(&stored, None), labels.0.to_string(), "{line}");
        assert_eq!(label(&slug, Some(&stored)), labels.1.to_string(), "{line}");
        checked += 1;
    }
    checked
}

fn groups(recording: &str) -> usize {
    let mut checked = 0;
    for line in recording.lines() {
        let (groups, chips): (Vec<(Option<String>, i64)>, Vec<DistrictChip>) =
            serde_json::from_str(line).unwrap();
        assert_eq!(merge_groups(&groups), chips, "{line}");
        checked += 1;
    }
    checked
}

#[test]
fn names_as_in_typescript() {
    assert!(names(include_str!("../tests/fixtures/shared-lib-10-names.jsonl")) > 200);
}

#[test]
fn groups_as_in_typescript() {
    assert!(groups(include_str!("../tests/fixtures/shared-lib-10-groups.jsonl")) > 50);
}

#[test]
#[ignore = "needs the full recording in SHARED_LIB_10_FULL"]
fn the_full_recording_as_in_typescript() {
    let folder = std::env::var("SHARED_LIB_10_FULL").unwrap();
    let read = |name: &str| std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap();
    assert!(names(&read("names")) > 20_000);
    assert!(groups(&read("groups")) > 3000);
}
