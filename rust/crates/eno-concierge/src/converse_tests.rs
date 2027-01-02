#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use serde_json::{Value, json};

use super::*;

/// One step a line: what was said, what the page counted, and what TypeScript answered (`w/small-reads/oracle/understand.ts`).
const CASES: &str = include_str!("../tests/fixtures/small-reads-converse.jsonl");

/// Answers with the counts of the recording, and says what was asked of it that TypeScript never asked.
struct Recorded<'a> {
    totals: &'a serde_json::Map<String, Value>,
    counts: &'a serde_json::Map<String, Value>,
    unknown: Mutex<Vec<String>>,
}

fn values(v: &Value) -> Values {
    v.as_object()
        .into_iter()
        .flatten()
        .map(|(k, n)| (k.clone(), n.as_i64().unwrap()))
        .collect()
}

#[allow(clippy::cast_possible_truncation)]
fn histogram(v: &Value) -> Option<PriceHistogram> {
    v.as_object()?;
    let f = |k: &str| v[k].as_f64().unwrap();
    let ints = |k: &str| {
        v[k].as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_i64().unwrap())
            .collect()
    };
    Some(PriceHistogram {
        total: f("total") as i64,
        min: f("min"),
        max: f("max"),
        edges: v["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_f64().unwrap())
            .collect(),
        counts: ints("counts"),
        at_edge: ints("atEdge"),
        at_min: f("atMin") as i64,
        at_max: f("atMax") as i64,
    })
}

impl Look for Recorded<'_> {
    async fn total(&self, href: String) -> Option<i64> {
        if let Some(n) = self.totals.get(&href) {
            return n.as_i64();
        }
        self.unknown.lock().unwrap().push(format!("total {href}"));
        None
    }

    async fn counts(&self, href: String, prices: bool) -> Option<Counts> {
        let key = format!("{href} {prices}");
        let Some(c) = self.counts.get(&key) else {
            self.unknown.lock().unwrap().push(format!("counts {key}"));
            return None;
        };
        c.as_object()?;
        let map = |v: &Value| {
            v.as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| (k.clone(), values(v)))
                .collect()
        };
        Some(Counts {
            facets: map(&c["facets"]),
            attr: map(&c["attr"]),
            prices: histogram(&c["prices"]),
        })
    }
}

fn talk(v: &Value) -> Talk {
    let q = |v: &Value| serde_json::from_value::<Question>(v.clone()).unwrap();
    Talk {
        href: v.get("href").map(|h| h.as_str().unwrap().to_owned()),
        asked: v
            .get("asked")
            .map(|a| a.as_array().unwrap().iter().map(q).collect()),
        asking: v.get("asking").map(|a| (!a.is_null()).then(|| q(a))),
    }
}

#[tokio::test]
async fn a_conversation_goes_as_in_typescript() {
    let extra = std::env::var("ENO_CONVERSE_FULL").ok();
    let full = extra.map(|path| std::fs::read_to_string(path).unwrap());
    let text = full.as_deref().unwrap_or(CASES);
    let mut wrong = Vec::new();
    let mut n = 0;
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let look = Recorded {
            totals: case["totals"].as_object().unwrap(),
            counts: case["counts"].as_object().unwrap(),
            unknown: Mutex::default(),
        };
        let said = &case["answer"];
        let answer = match said["pick"].as_str() {
            Some(pick) => Answer::Pick(pick),
            None => Answer::Text(said["text"].as_str().unwrap()),
        };
        let lang = case["lang"].as_str().unwrap();
        let ours = converse(&talk(&case["talk"]), answer, lang, &Names::new(), &look).await;
        let ours = serde_json::to_value(ours).unwrap();
        let unknown = look.unknown.into_inner().unwrap();
        n += 1;
        if ours != case["out"] || !unknown.is_empty() {
            wrong.push(format!(
                "{} {} {unknown:?}\n  ts   {}\n  rust {ours}",
                case["talk"], case["answer"], case["out"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {n} differ:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    let _ = json!(null);
}
