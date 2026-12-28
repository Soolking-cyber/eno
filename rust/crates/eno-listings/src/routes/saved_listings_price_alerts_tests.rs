#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn a_body_is_refused_where_typescript_refuses_it() {
    let cases = include_str!("../../tests/fixtures/saved-listings-switch.jsonl");
    assert!(cases.lines().count() > 100);
    for line in cases.lines() {
        let (body, ok): (String, bool) = serde_json::from_str(line).unwrap();
        let parsed = js_compat::json::parse_bytes(body.as_bytes()).ok();
        let parsed = parsed.as_ref().and_then(parse);
        assert_eq!(parsed.is_some(), ok, "{line}");
    }
}
