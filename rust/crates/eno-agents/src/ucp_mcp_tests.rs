//! Against `oracle/mcp.ts`: zod's reading of the arguments and what `idempotent` was given.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::ucp_http::tests::rows;

const PROFILE: &str = "https://a.vn/";

fn assert_read_as_zod(recorded: &str, at_least: usize) {
    let mut seen = 0;
    for row in rows(recorded) {
        let tool = Tool::by_name(row[0].as_str().unwrap()).unwrap();
        let text = row[1].as_str().unwrap();
        let given = js_compat::json::parse(text).unwrap();
        let about = format!("{} {text}", tool.name());
        let wanted = &row[2];
        match arguments(tool, given.as_object().unwrap()) {
            Err(what) => assert_eq!(what, wanted["bad"].as_str().unwrap_or("fine"), "{about}"),
            Ok(args) => {
                let kept = repeat(tool, &args, PROFILE).map(
                    |Repeat { scope, key, asked }| json!({ "scope": scope, "key": key, "asked": asked }),
                );
                assert_eq!(kept.as_ref(), wanted.get("kept"), "{about}");
                let read = as_javascript(Value::Object(args));
                let read = js_compat::json::stringify(&read).unwrap();
                assert_eq!(read, wanted["ok"].as_str().unwrap_or(text), "{about}");
                assert!(wanted.get("ok").is_some(), "{about}");
            }
        }
        seen += 1;
    }
    assert!(seen > at_least, "{seen}");
}

#[test]
fn checkout_arguments_as_typescript() {
    assert_read_as_zod(
        include_str!("../tests/fixtures/ucp-mcp-checkout-arguments.jsonl"),
        180,
    );
}

#[test]
fn catalog_arguments_as_typescript() {
    assert_read_as_zod(
        include_str!("../tests/fixtures/ucp-mcp-catalog-arguments.jsonl"),
        100,
    );
}

#[test]
fn the_descriptors_name_every_tool() {
    let listed: Vec<&str> = DESCRIPTORS
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(listed, Tool::ALL.map(Tool::name));
}

/// `fromOutcome` and the answers to a platform that cannot be served (`route.test.ts` holds TypeScript to the same).
#[test]
fn an_outcome_in_the_words_of_mcp() {
    let id = json!(7);
    let of = |status, code: &str| Outcome {
        status,
        body: checkout_error(code, "Why.", Severity::Recoverable, None),
        keep: false,
    };
    for (status, rpc) in [(409, -32000), (503, -32000), (500, -32603)] {
        let said = from_outcome(&id, of(status, "c"));
        let error = json!({ "code": rpc, "message": "Why.", "data": { "code": "c" } });
        assert_eq!(said.status, status);
        assert_eq!(
            said.body,
            json!({ "jsonrpc": "2.0", "id": 7, "error": error })
        );
    }
    for status in [200, 404] {
        let said = from_outcome(&id, of(status, "c"));
        let result = &said.body["result"];
        assert_eq!((said.status, result.get("isError")), (200, None));
        let text = result["content"][0]["text"].as_str().unwrap();
        assert_eq!(text, result["structuredContent"].to_string());
    }
    let refused = |code, status| AgentCheck::Refused {
        code,
        content: "C.".to_owned(),
        status,
    };
    let said = admit(&id, refused("profile_unreachable", 424)).unwrap_err();
    let data = json!({ "code": "profile_unreachable", "content": "C." });
    assert_eq!((said.status, &said.body["error"]["data"]), (424, &data));
    assert_eq!(said.body["error"]["code"], -32001);
    let said = admit(&id, refused("capabilities_incompatible", 200)).unwrap_err();
    let message = &said.body["result"]["structuredContent"]["messages"][0];
    assert_eq!(message["severity"], "unrecoverable");
    let limited = AgentCheck::RateLimited {
        content: String::new(),
        reset_sec: 17,
    };
    assert_eq!(admit(&id, limited).unwrap_err(), limited_reply(&id, 17));
}
