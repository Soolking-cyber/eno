#![allow(clippy::unwrap_used)]

use serde_json::json;

use super::*;

#[test]
fn the_body_is_held_to_the_schema() {
    let ok = |v: Value| body_of(&v).is_some();
    assert!(ok(json!({ "text": "a room" })));
    assert!(ok(json!({ "text": "a room", "lang": "ko", "other": 1 })));
    assert!(ok(json!({ "text": "a room", "talk": {} })));
    assert!(ok(
        json!({ "pick": "any", "talk": { "href": "/?q=a", "asked": ["area"], "asking": null } })
    ));
    for bad in [
        json!([]),
        json!("a room"),
        json!({}),
        json!({ "text": "   " }),
        json!({ "text": null }),
        json!({ "text": 1 }),
        json!({ "pick": "any" }),
        json!({ "text": "a", "pick": "any" }),
        json!({ "text": "a", "pick": "any", "talk": {} }),
        json!({ "talk": {} }),
        json!({ "text": "a", "talk": null }),
        json!({ "text": "a", "lang": null }),
        json!({ "text": "a", "lang": "a-long-language" }),
        json!({ "text": "a".repeat(201) }),
        json!({ "text": "a", "talk": { "asked": ["nope"] } }),
        json!({ "text": "a", "talk": { "asked": null } }),
        json!({ "text": "a", "talk": { "asking": "nope" } }),
        json!({ "text": "a", "talk": { "href": null } }),
        json!({ "text": "a", "talk": { "href": "a".repeat(1_201) } }),
    ] {
        assert!(!ok(bad.clone()), "{bad}");
    }
    let body = body_of(&json!({ "text": "  a room  " })).unwrap();
    assert_eq!(body.text.as_deref(), Some("a room"));
}
