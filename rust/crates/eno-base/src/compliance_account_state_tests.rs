//! `oracle/pure.ts` of `shared:lib/compliance#1`: states and dates as TypeScript answers.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::compliance_legal_amendment as law;
use serde_json::{Value, json};

fn full(kept: &str) -> String {
    match std::env::var("COMPLIANCE_1_FULL") {
        Ok(dir) => std::fs::read_to_string(format!("{dir}/dates.jsonl")).unwrap(),
        Err(_) => kept.to_owned(),
    }
}

fn told<T: serde::Serialize>(answer: Result<T, law::NotIso>) -> Value {
    answer.map_or_else(
        |error| json!({ "error": error.to_string() }),
        |value| json!(value),
    )
}

/// Every pair of states, and dates good and bad: `oracle/pure.ts` asked TypeScript.
#[test]
fn states_and_dates_of_typescript() {
    let kept = include_str!("../tests/fixtures/shared-lib_compliance-1-dates.jsonl");
    let mut seen = std::collections::BTreeMap::new();
    for line in full(kept).lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let a = &case["a"];
        let text = |v: &Value| v.as_str().unwrap().to_owned();
        let status = |v: &Value| VerificationStatus::parse(&text(v)).unwrap();
        let kind = text(&case["f"]);
        let got = match kind.as_str() {
            "state" => {
                let s = status(a);
                assert_eq!(s.as_str(), text(a));
                json!([s.account_state(), s.can_publish(), s.can_message()])
            }
            "step" => {
                let (from, to) = (status(&a[0]), status(&a[1]));
                let refused = assert_transition(from, to).err();
                let refused = refused.map(|error| json!({ "error": error }));
                json!([from.can_transition(to), refused])
            }
            "gate" => json!(identity_gate_enforced(a.as_str())),
            "date" => json!([told(law::date_vi(&text(a))), told(law::date_en(&text(a)))]),
            "between" => told(law::days_between(&text(&a[0]), &text(&a[1]))),
            "problem" => json!(law::amendment_dates_problem(&law::LegalAmendment {
                published: text(&a[0]).leak(),
                in_force: text(&a[1]).leak(),
                immediate: a[2] == true,
            })),
            "records" => {
                let record = |a: law::LegalAmendment| {
                    assert_eq!(law::amendment_dates_problem(&a), None);
                    json!([
                        { "published": a.published, "inForce": a.in_force, "immediate": a.immediate },
                        told(law::amended_dates(&a)),
                    ])
                };
                json!([
                    record(law::LEGAL_AMENDMENT),
                    record(law::REGULATIONS_AMENDMENT),
                    record(law::PROHIBITED_AMENDMENT),
                    law::MIN_NOTICE_DAYS,
                ])
            }
            other => unreachable!("{other}"),
        };
        assert_eq!(got, case["out"], "{line}");
        *seen.entry(kind).or_insert(0) += 1;
    }
    assert_eq!(seen.len(), 7, "{seen:?}");
    assert_eq!((seen["step"], seen["state"]), (36, 6));
    for odd in ["", "Verified", "verified ", "constructor"] {
        assert_eq!(VerificationStatus::parse(odd), None);
    }
}
