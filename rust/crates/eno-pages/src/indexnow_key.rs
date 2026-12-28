//! `src/lib/indexnow-key.ts`; unit `shared:lib#23`, note `shared-lib-23.md`.
//!
//! The `/<key>.txt` rewrite of that file is in `rust/contract/http.json`, which the guard reads.

/// The value of `INDEXNOW_KEY` as a key: 8 to 128 of `A-Z a-z 0-9 -`. A malformed one is no key.
pub fn read_indexnow_key(raw: Option<&str>) -> Option<&str> {
    let key = js_compat::text::trim(raw?);
    let shaped = (8..=128).contains(&key.len())
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    shaped.then_some(key)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn the_same_keys_as_typescript() {
        let cases: Vec<(Option<String>, Option<String>)> =
            serde_json::from_str(include_str!("../tests/fixtures/shared-lib-23-key.json")).unwrap();
        for (raw, key) in cases {
            assert_eq!(read_indexnow_key(raw.as_deref()), key.as_deref(), "{raw:?}");
        }
    }
}
