//! `focus.rs` against what `oracle/pure.ts` recorded from the TypeScript.
#![allow(clippy::unwrap_used)]

use serde_json::json;

use super::*;

fn texts(v: &Value) -> Vec<String> {
    let texts = v.as_array().unwrap().iter();
    texts.map(|s| s.as_str().unwrap().to_owned()).collect()
}

#[test]
fn as_the_typescript_answers() {
    // 2026-12-26T03:04:05.678Z
    let now = DbTime::from_millis(1_798_254_245_678).unwrap();
    let (mut merges, mut lines) = (0, 0);
    for line in include_str!("../tests/fixtures/shared-lib_classroom-2-focus.jsonl").lines() {
        let case = js_compat::json::parse(line).unwrap();
        if case[0] == "focus" {
            let items = parse_focus_items(&case[1]);
            assert_eq!(json!(items), case[2], "{line}");
            let n = usize::try_from(case[3].as_u64().unwrap()).unwrap();
            assert_eq!(json!(working_on_lines(&case[1], n)), case[4], "{line}");
            let found: Vec<(FocusKind, String)> = case[5]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| {
                    let label = f[1].as_str().unwrap().to_owned();
                    (FocusKind::of(Some(&f[0])).unwrap(), label)
                })
                .collect();
            let merged = merge_focus(items, &found, &texts(&case[6]), now);
            assert_eq!(json!(merged), case[7], "{line}");
            merges += 1;
        } else {
            let labels = [
                "past tense -ed",
                "Past  Tense -ED",
                "th",
                "the 'th' sound",
                " a ",
            ];
            let mut stored: Vec<Value> = labels
                .iter()
                .flat_map(|label| {
                    FocusKind::ALL.map(|kind| json!({ "kind": kind, "label": label }))
                })
                .take(14)
                .collect();
            for kind in ["pronunciation", "grammar", "vocabulary"] {
                stored.push(json!({ "kind": kind, "label": "th" }));
            }
            let merged = merge_focus(
                parse_focus_items(&Value::from(stored)),
                &[],
                &texts(&json!([case[1]])),
                now,
            );
            let credited: Vec<String> = merged
                .into_iter()
                .filter(|item| item.right_streak > 0)
                .map(|item| item.key)
                .collect();
            assert_eq!(json!(credited), case[2], "{line}");
            lines += 1;
        }
    }
    assert!(merges > 20 && lines > 70, "{merges} {lines}");
}
