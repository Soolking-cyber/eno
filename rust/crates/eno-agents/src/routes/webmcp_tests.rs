#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use serde_json::{Value, json};

use super::*;

/// One call a line: what the caller sent, what the tools answered, what was asked of them and what TypeScript answered
/// (`w/small-reads/oracle/webmcp.ts`).
const CASES: &str = include_str!("../../tests/fixtures/small-reads-webmcp.jsonl");

struct Fake<'a> {
    case: &'a Value,
    calls: Mutex<Vec<Value>>,
}

impl Fake<'_> {
    fn answer(&self, name: &str, args: Map<String, Value>) -> Result<Value, ToolFailure> {
        self.calls.lock().unwrap().push(json!([name, args]));
        let reply = &self.case["replies"][name];
        if let Some(error) = reply.get("__error") {
            let text = |i: usize| error[i].as_str().map(str::to_owned);
            return Err(ToolError {
                code: text(0).unwrap().into(),
                message: text(1).unwrap().into(),
                detail: text(2),
            }
            .into());
        }
        Ok(reply.clone())
    }
}

impl Backend for Fake<'_> {
    fn has_shop(&self) -> bool {
        self.case["shop"] == true
    }

    async fn chat(
        &self,
        name: &'static str,
        args: Map<String, Value>,
    ) -> Result<Value, ToolFailure> {
        self.answer(name, args)
    }

    async fn shop(
        &self,
        name: &'static str,
        args: Map<String, Value>,
    ) -> Result<Value, ToolFailure> {
        self.answer(name, args)
    }

    async fn saved(&self, take: usize) -> Result<Vec<Saved>, ToolFailure> {
        let text = |v: &Value| v.as_str().map(str::to_owned);
        Ok(self.case["saved"]
            .as_array()
            .unwrap()
            .iter()
            .take(take)
            .map(|l| Saved {
                id: text(&l["id"]).unwrap(),
                title: text(&l["title"]).unwrap(),
                price: l["price"].as_f64().unwrap(),
                price_unit: text(&l["price_unit"])
                    .or_else(|| text(&l["priceUnit"]))
                    .unwrap(),
                status: text(&l["status"]).unwrap(),
                district: text(&l["district"]),
                city: text(&l["city"]),
            })
            .collect())
    }
}

/// As the route writes it.
fn written(v: &Value) -> Value {
    serde_json::from_str(&js_compat::json::stringify(v).unwrap()).unwrap()
}

#[tokio::test]
async fn the_answers_are_those_of_typescript() {
    let full = std::env::var("ENO_WEBMCP_FULL")
        .ok()
        .map(|path| std::fs::read_to_string(path).unwrap());
    let mut wrong = Vec::new();
    for line in full.as_deref().unwrap_or(CASES).lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let fake = Fake {
            case: &case,
            calls: Mutex::default(),
        };
        let tool = case["tool"].as_str().unwrap();
        assert!(is_tool(tool));
        let ours = answer_of(&fake, tool, case["input"].as_object().unwrap()).await;
        let calls = Value::Array(fake.calls.into_inner().unwrap());
        let ours = ours.map(|v| written(&v)).ok().unwrap_or(Value::Null);
        if ours != case["out"] || calls != case["calls"] {
            wrong.push(format!(
                "{tool} {}\n  ts   {} {}\n  rust {ours} {calls}",
                case["input"], case["out"], case["calls"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(8)].join("\n")
    );
}

#[test]
fn the_body_is_held_to_the_schema() {
    assert!(body_of(&json!({ "tool": "read_chat" })).is_some());
    assert!(body_of(&json!({ "tool": "read_chat", "input": {}, "x": 1 })).is_some());
    for bad in [
        json!({}),
        json!({ "tool": "delete_listing" }),
        json!({ "tool": "read_chat", "input": [] }),
        json!({ "tool": "read_chat", "input": null }),
        json!({ "tool": "constructor" }),
        json!([]),
    ] {
        assert!(body_of(&bad).is_none(), "{bad}");
    }
}
