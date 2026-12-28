#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;

/// What the other units answered in TypeScript for one case; a question it did not ask there fails the test.
struct Table(Value);

impl Table {
    fn of(&self, table: &str, key: &str) -> &Value {
        self.0[table]
            .get(key)
            .unwrap_or_else(|| panic!("TypeScript never asked {table} {key}"))
    }
}

impl SuggestionRules for Table {
    fn contains_phone_number(&self, text: &str) -> bool {
        self.of("phone", text).as_bool().unwrap()
    }
    fn has_banned_word(&self, text: &str) -> bool {
        !self.of("banned", text).is_null()
    }
    fn is_hcmc_area(&self, area: &str) -> bool {
        ["District 1", "Thu Duc City (D2 & D9)", "Binh Thanh"].contains(&area)
    }
    fn clean(&self, entry: &Value) -> Value {
        // The recording's key is `JSON.stringify` of the entry, in the order it was built.
        self.of("clean", &entry.to_string()).clone()
    }
    fn norm_employer(&self, name: &str) -> String {
        self.of("norm", name).as_str().unwrap().to_owned()
    }
    fn is_generic_employer(&self, normalised: &str) -> bool {
        self.of("generic", normalised).as_bool().unwrap()
    }
}

#[test]
fn website_keys_as_typescript() {
    let cases = include_str!("../tests/fixtures/schools-2-website.jsonl");
    let mut n = 0;
    for line in cases.lines() {
        let (url, key): (Option<String>, Option<String>) = serde_json::from_str(line).unwrap();
        assert_eq!(website_key(url.as_deref()), key, "{line}");
        n += 1;
    }
    assert!(n > 1000, "{n}");
}

#[test]
fn suggestions_as_typescript() {
    let cases = [
        include_str!("../tests/fixtures/schools-2-suggest-0.jsonl"),
        include_str!("../tests/fixtures/schools-2-suggest-1.jsonl"),
        include_str!("../tests/fixtures/schools-2-suggest-2.jsonl"),
        include_str!("../tests/fixtures/schools-2-suggest-3.jsonl"),
    ]
    .concat();
    let mut n = 0;
    for line in cases.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let input = &case["input"];
        let districts: Option<Vec<String>> =
            serde_json::from_value(input["districts"].clone()).unwrap();
        let input = SuggestionInput {
            name: input["name"].as_str().unwrap(),
            kind: input["kind"].as_str().unwrap(),
            website: input["website"].as_str(),
            districts: districts.as_deref(),
            note: input["note"].as_str(),
        };
        let got = match check_suggestion_with(&input, &Table(case["rules"].clone())) {
            Ok(value) => json!({"ok": true, "value": value}),
            Err(code) => json!({"ok": false, "code": code}),
        };
        assert_eq!(got, case["out"], "{line}");
        n += 1;
    }
    assert!(n > 200, "{n}");
}
