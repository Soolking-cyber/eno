//! `src/lib/tools/canonical.ts`; unit `shared:lib/tools#1`, note `shared-lib_tools-1.md`.
//!
//! What a person approved, as one string: the spec in canonical JSON, and its digest. Not the `canonicalJson` of the audit log.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt::Write;

/// Object keys sorted as `Array.prototype.sort` sorts them (UTF-16 order), no spaces, arrays in order.
///
/// The TypeScript throws for what is not JSON (a non-finite number, `undefined`, a `Date`); a [`Value`] can hold none of those.
#[must_use]
pub fn canonical_json(v: &Value) -> String {
    let mut out = String::new();
    write_value(v, &mut out);
    out
}

fn write_value(v: &Value, out: &mut String) {
    match v {
        // `Value`'s own text of these is the text `JSON.stringify` gives.
        Value::Null | Value::Bool(_) | Value::String(_) => {
            let _ = write!(out, "{v}");
        }
        Value::Number(n) => match n.as_f64() {
            Some(n) => out.push_str(&js_compat::number::to_string(n)),
            None => out.push_str("null"),
        },
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| js_compat::order::compare_utf16(a.0, b.0));
            out.push('{');
            for (i, (key, value)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{}:", Value::String(key.clone()));
                write_value(value, out);
            }
            out.push('}');
        }
    }
}

/// The first 16 hex digits of the SHA-256 of [`canonical_json`].
#[must_use]
pub fn tool_digest(v: &Value) -> String {
    Sha256::digest(canonical_json(v).as_bytes())
        .iter()
        .take(8)
        .fold(String::with_capacity(16), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn says_what_the_typescript_says() {
        let rows = include_str!("../tests/fixtures/shared-lib_tools-1-canonical.jsonl");
        for line in rows.lines() {
            let (input, canonical, digest): (String, String, String) =
                serde_json::from_str(line).unwrap();
            let value: Value = serde_json::from_str(&input).unwrap();
            assert_eq!(canonical_json(&value), canonical, "{input}");
            assert_eq!(tool_digest(&value), digest, "{input}");
        }
    }
}
