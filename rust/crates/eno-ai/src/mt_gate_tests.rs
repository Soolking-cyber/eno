//! `mt-gate.jsonl` is what `oracle/gate.ts` recorded from TypeScript. `MT_GATE_FULL=<the unpacked full recording>` runs that one too.

#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};

use super::*;

const CASES: &str = include_str!("../tests/fixtures/mt-gate.jsonl");

fn shown(quantities: &[Quantity]) -> Value {
    let one = |q: &Quantity| json!([q.values, q.raw, q.unit]);
    quantities.iter().map(one).collect()
}

fn check(lines: &str) -> (usize, HashSet<String>) {
    let (mut seen, mut reasons) = (0, HashSet::new());
    for line in lines.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        let (one, two) = (c[1].as_str().unwrap(), c[2].as_str().unwrap());
        let (three, four) = (c[3].as_str(), c[4].as_str());
        match c[0].as_str().unwrap() {
            "gate" => {
                let got = gate_translation(one, two, three, four, c[5].as_bool().unwrap());
                assert_eq!(got.map(MtReject::as_str), c[6].as_str(), "{line}");
                reasons.insert(format!("{got:?}"));
            }
            "parts" => {
                let (a, b) = (
                    quantities_in(one, three, true),
                    quantities_in(two, four, false),
                );
                assert_eq!(json!([shown(&a), shown(&b)]), json!([c[5], c[6]]), "{line}");
                assert_eq!(json!(keeps_quantities(&a, &b)), c[7], "{line}");
                let codes = codes_in(one);
                assert_eq!(json!(codes), c[8], "{line}");
                let kept: Vec<bool> = codes.iter().map(|code| keeps_code(two, code)).collect();
                assert_eq!(json!(kept), c[9], "{line}");
            }
            other => panic!("{other}"),
        }
        seen += 1;
    }
    (seen, reasons)
}

#[test]
fn as_in_typescript() {
    let (seen, reasons) = check(CASES);
    // Kept, and refused for each of the six reasons.
    assert!(seen > 400 && reasons.len() == 7, "{seen} {reasons:?}");
    if let Ok(path) = std::env::var("MT_GATE_FULL") {
        let (seen, _) = check(&std::fs::read_to_string(path).unwrap());
        assert!(seen > 50_000, "{seen}");
        println!("{seen} cases");
    }
}

/// The longest chunk, built against each pattern. Without a bound of time this would show as a test that hangs.
#[test]
fn hostile_texts_end_soon() {
    const LONG: usize = 28_000;
    let texts = [
        format!("a/{}_", "1".repeat(LONG)),
        format!("{}ế", "1".repeat(LONG)),
        format!("{}ế", "1.".repeat(LONG / 2)),
        format!("12{}ế", " ".repeat(LONG)),
        "{ ".repeat(LONG / 2),
        format!("{{{}", "1 ".repeat(LONG / 2)),
        "a1b ".repeat(LONG / 4),
        "11 ".repeat(LONG / 3),
        (0..LONG / 18).map(|n| format!("a{n:04} ")).collect(),
    ];
    for text in &texts {
        let started = std::time::Instant::now();
        let turned: String = text.split(' ').rev().collect::<Vec<_>>().join(" ");
        for hypothesis in [text, &turned] {
            let _ = gate_translation(text, hypothesis, Some("vi"), Some("en"), false);
        }
        let took = started.elapsed();
        println!("{:.12}: {took:?}", text);
        assert!(took.as_secs() < 20, "{:.12} {took:?}", text);
    }
}
