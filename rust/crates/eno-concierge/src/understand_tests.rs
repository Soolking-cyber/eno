#![allow(clippy::unwrap_used)]

use serde_json::Value;

use super::*;

/// `[sentence, lang, with names, what TypeScript answered]` a line (`w/small-reads/oracle/understand.ts`).
const CASES: &str = include_str!("../tests/fixtures/small-reads-understand.jsonl");
const NAMES: &str = include_str!("../tests/fixtures/small-reads-names.json");

#[test]
fn every_pattern_and_table_is_there() {
    assert!(everything_loads());
    assert!(crate::converse::everything_loads());
    assert_eq!(named_strings().len(), 29);
}

#[test]
fn sentences_are_understood_as_typescript_understands_them() {
    let names: Names = serde_json::from_str(NAMES).unwrap();
    let extra = std::env::var("ENO_UNDERSTAND_FULL").ok();
    let full = extra.map(|path| std::fs::read_to_string(path).unwrap());
    let text = full.as_deref().unwrap_or(CASES);
    let mut wrong = Vec::new();
    let mut n = 0;
    for line in text.lines() {
        let (sentence, lang, named, theirs): (String, String, u8, Value) =
            serde_json::from_str(line).unwrap();
        let empty = Names::new();
        let ours = understand_search(&sentence, &lang, if named == 1 { &names } else { &empty });
        let ours = serde_json::to_value(ours).unwrap();
        n += 1;
        if ours != theirs {
            wrong.push(format!(
                "{sentence:?} [{lang}]\n  ts   {theirs}\n  rust {ours}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {n} differ:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(15)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
