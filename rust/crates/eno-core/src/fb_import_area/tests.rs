#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::Value;

use super::*;

/// `[text, facebook, typed with no city, typed with Đà Nẵng]`, from `area.ts`.
const RECORDED: &str = include_str!("../../tests/fixtures/shared-lib_fb-import-1-area.jsonl");

#[test]
fn answers_as_the_typescript() {
    assert!(MARKS.is_some());
    assert!(PROVINCES.len() > 34);
    let mut seen = 0;
    let mut wrong = Vec::new();
    for line in RECORDED.lines() {
        let case: Vec<Value> = serde_json::from_str(line).unwrap();
        let text = case[0].as_str();
        let area = |at: usize| Area {
            district: case[at].as_str().map(str::to_owned),
            city: case[at + 1].as_str().map(str::to_owned),
        };
        for (at, got) in [
            (1, area_from_facebook(text)),
            (3, area_from_typed(text, None)),
            (5, area_from_typed(text, Some("Đà Nẵng"))),
        ] {
            seen += 1;
            if got != area(at) {
                wrong.push(format!(
                    "{text:?} #{at}: {got:?}, TypeScript {:?}",
                    area(at)
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {seen}: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(30)]
    );
    assert!(seen > 1300);
}
