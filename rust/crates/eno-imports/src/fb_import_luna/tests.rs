#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};

use super::*;

#[tokio::test]
async fn without_a_key_nothing_is_asked() {
    let error = ask_luna(None, "s", &json!({ "type": "OBJECT" }), "{}", None).await;
    assert_eq!(error.unwrap_err().to_string(), "luna_off");
    assert_eq!(LunaError::Status(503).to_string(), "luna_503");
    assert_eq!(LunaError::NoAnswer.to_string(), "luna_no_answer");
}

#[test]
fn the_photo_goes_before_the_listing() {
    let body = body("s", &json!({ "type": "STRING" }), "l", Some("QUJD"));
    assert_eq!(
        body["input"][0]["content"],
        json!([
            { "type": "input_image", "image_url": "data:image/jpeg;base64,QUJD" },
            { "type": "input_text", "text": "l" },
        ])
    );
    assert_eq!(
        js_compat::json::stringify(&body["input"][0]["content"][0]).unwrap(),
        r#"{"type":"input_image","image_url":"data:image/jpeg;base64,QUJD"}"#
    );
}

/// `strictSchema` and `outputText`, from `oracle/pure.ts`.
#[test]
fn schemas_and_answers_as_the_typescript() {
    let recorded = include_str!("../../tests/fixtures/shared-lib_fb-import-1-pure.jsonl");
    let mut seen = 0;
    for line in recorded.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        match case["f"].as_str().unwrap() {
            "strict" => {
                let got = js_compat::json::stringify(&strict_schema(&case["a"])).unwrap();
                assert_eq!(got, case["out"].as_str().unwrap());
            }
            "output" => assert_eq!(json!(output_text(&case["a"])), case["out"], "{line}"),
            _ => continue,
        }
        seen += 1;
    }
    assert!(seen > 12, "{seen}");
}
