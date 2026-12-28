#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use serde_json::Value;

use super::*;

fn recorded() -> Value {
    serde_json::from_str(include_str!(
        "../tests/fixtures/area-concierge-3-lines.json"
    ))
    .unwrap()
}

#[test]
fn every_list_compiles() {
    let l = lists().unwrap();
    assert!(trust_claims().unwrap().len() == 17);
    assert!(l.ban.len() > 100 && l.card.len() > 9);
    assert_eq!(l.t2s.len(), 111);
}

#[test]
fn the_lines_and_names_of_each_language() {
    let recorded = recorded();
    for l in SpokenLanguage::ALL {
        let lines = serde_json::to_value(lines_for(l)).unwrap();
        assert_eq!(lines, recorded["lines"][l.code()], "{}", l.code());
        assert_eq!(recorded["names"][l.code()], l.name());
    }
    assert_eq!(recorded["names"].as_object().unwrap().len(), 10);
}

#[test]
fn the_language_of_the_app() {
    for case in recorded()["spoken"].as_array().unwrap() {
        let x = case[0].as_str().unwrap();
        assert_eq!(case[1], spoken_language(Some(x)).code(), "{x:?}");
    }
    assert_eq!(spoken_language(None), SpokenLanguage::En);
}

#[test]
fn warming_returns_and_the_lists_are_there() {
    warm_language_lists();
    warm_language_lists();
    assert_eq!(norm("  วี  ซ่า "), "วีซ่า");
}

/// Every code point between two letters, as `norm` reads it: `CONCIERGE_SWEEP` names the unzipped `oracle/full/sweep.jsonl.gz`.
/// Ranges of one kind (0 removed, 1 a space, 2 kept), then the ones that change.
#[test]
#[ignore = "needs the full recording"]
fn every_code_point_as_typescript() {
    let text = std::fs::read_to_string(std::env::var("CONCIERGE_SWEEP").unwrap()).unwrap();
    let mut wrong = Vec::new();
    let mut seen = 0;
    for line in text.split('\n').filter(|l| !l.is_empty()) {
        let row: Vec<Value> = serde_json::from_str(line).unwrap();
        let from = u32::try_from(row[0].as_u64().unwrap()).unwrap();
        let (to, kind, changed) = match row[1].as_str() {
            Some(changed) => (from, 3, changed),
            None => (
                u32::try_from(row[1].as_u64().unwrap()).unwrap(),
                row[2].as_u64().unwrap(),
                "",
            ),
        };
        for c in (from..=to).filter_map(char::from_u32) {
            seen += 1;
            let expected = match kind {
                0 => "ab".to_owned(),
                1 => "a b".to_owned(),
                2 => format!("a{c}b"),
                _ => changed.to_owned(),
            };
            // Letters in the Unicode tables here, unassigned to Bun's: the one known difference.
            let newer = matches!(c, '\u{a7dd}' | '\u{a7e2}' | '\u{ab6c}' | '\u{ab6d}');
            if !newer && norm(&format!("a{c}b")) != expected {
                wrong.push(u32::from(c));
            }
        }
    }
    assert_eq!(seen, 0x11_0000 - 0x800);
    let shown: Vec<String> = wrong.iter().take(40).map(|c| format!("{c:x}")).collect();
    assert!(wrong.is_empty(), "{} differ: {shown:?}", wrong.len());
}
