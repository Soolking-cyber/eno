//! `src/lib/publish-funnel-codes.ts`; unit `area:listings#4`, note `area-listings-4.md`.
//!
//! The only words the public, signed-out report of a Publish tap may store.

#![warn(unused, clippy::all, clippy::todo)]

use serde_json::Value;

const CLIENT_PUBLISH_OUTCOMES: [&str; 5] = [
    "client_missing_fields",
    "client_contact_in_name",
    "client_contact_in_text",
    "client_banned_words",
    "client_signin_required",
];

const MISSING_FIELD_KEYS: [&str; 12] = [
    "photo",
    "category",
    "subcategory",
    "provider",
    "teacher",
    "title",
    "description",
    "condition",
    "details",
    "price",
    "location",
    "contact",
];

#[must_use]
pub fn is_client_publish_outcome(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|s| CLIENT_PUBLISH_OUTCOMES.contains(&s))
}

/// The known field keys of an array, each once, in the order they came; anything else is dropped.
#[must_use]
pub fn missing_fields_of(v: &Value) -> Vec<&'static str> {
    let mut out = Vec::new();
    for item in v.as_array().into_iter().flatten() {
        let key = item
            .as_str()
            .and_then(|s| MISSING_FIELD_KEYS.into_iter().find(|k| *k == s));
        if let Some(key) = key
            && !out.contains(&key)
        {
            out.push(key);
        }
    }
    out
}

pub const MISSING_FIELD_PREFIX: &str = "missing_field:";

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn as_the_typescript() {
        let cases = include_str!("../tests/fixtures/area-listings-4-codes.jsonl");
        let mut n = 0;
        for line in cases.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            assert_eq!(is_client_publish_outcome(&case["v"]), case["is"], "{line}");
            assert_eq!(
                serde_json::to_value(missing_fields_of(&case["v"])).unwrap(),
                case["missing"],
                "{line}"
            );
            n += 1;
        }
        assert!(n > 20);
    }
}
