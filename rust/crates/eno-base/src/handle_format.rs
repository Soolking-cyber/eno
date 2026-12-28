//! `src/lib/handle-format.ts`; unit `shared:lib#19`, note `shared-lib-19.md`.
//!
//! Others also import `HANDLE_RE`.

use std::collections::HashSet;
use std::hash::BuildHasher;
use std::sync::LazyLock;

use eno_db::DbError;
use js_compat::text::utf16_truncate;
use serde::Deserialize;

/// The source of `HANDLE_RE`; [`is_handle_shape`] is its test.
pub const HANDLE_RE: &str = "^[a-z][a-z0-9_-]{1,28}[a-z0-9]$";

#[derive(Debug)]
pub enum HandleError {
    Invalid,
    Reserved,
    Taken,
    Db(DbError),
}

impl From<DbError> for HandleError {
    fn from(e: DbError) -> Self {
        Self::Db(e)
    }
}

impl std::fmt::Display for HandleError {
    /// The message the TypeScript error carries.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid => f.write_str("invalid"),
            Self::Reserved => f.write_str("reserved"),
            Self::Taken => f.write_str("taken"),
            Self::Db(e) => e.fmt(f),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lists {
    reserved_handles: HashSet<String>,
}

/// `RESERVED`, from the exported list. The test below fails if the file does not parse.
static RESERVED: LazyLock<HashSet<String>> = LazyLock::new(|| {
    serde_json::from_str::<Lists>(include_str!("../../../contract/content-lists.json"))
        .map(|l| l.reserved_handles)
        .unwrap_or_default()
});

#[must_use]
pub fn is_handle_shape(h: &str) -> bool {
    let b = h.as_bytes();
    (3..=30).contains(&b.len())
        && b.first().is_some_and(u8::is_ascii_lowercase)
        && b.last()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
}

#[must_use]
pub fn is_reserved_handle(h: &str) -> bool {
    RESERVED.contains(h) || RESERVED.contains(&h.replace(['-', '_'], ""))
}

/// Validates an already lower-cased candidate.
pub fn validate_handle(h: &str) -> Result<(), HandleError> {
    if !is_handle_shape(h) {
        return Err(HandleError::Invalid);
    }
    if is_reserved_handle(h) {
        return Err(HandleError::Reserved);
    }
    Ok(())
}

/// `Math.floor(Math.random() * n)`: not for secrets, as in TypeScript.
#[must_use]
pub fn random_below(n: u64) -> u64 {
    // Every `RandomState` has keys of its own.
    std::collections::hash_map::RandomState::new().hash_one(0_u8) % n.max(1)
}

#[must_use]
pub fn slugify_handle(name: Option<&str>) -> String {
    let folded = crate::fold::fold(name.unwrap_or(""));
    // `[^a-z0-9]+` to "-", with no "-" at either end (so no "--" either).
    let joined = folded
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let mut s = utf16_truncate(&joined, 30).trim_end_matches('-').to_owned();
    if !s.starts_with(|c: char| c.is_ascii_lowercase()) {
        s = utf16_truncate(&format!("u{s}"), 30)
            .trim_end_matches('-')
            .to_owned();
    }
    while s.len() < 3 {
        s.push_str(&random_below(10).to_string());
    }
    s
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn as_typescript() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-19-handle.jsonl").lines() {
            let v: Value = serde_json::from_str(line).unwrap();
            let input = v["in"].as_str();
            let got = slugify_handle(input);
            // Random digits are recorded as "#".
            let want = v["slug"].as_str().unwrap();
            assert_eq!(got.len(), want.len(), "{input:?} {got}");
            for (g, w) in got.chars().zip(want.chars()) {
                assert!(
                    g == w || (w == '#' && g.is_ascii_digit()),
                    "{input:?} {got} {want}"
                );
            }
            if let Some(h) = input {
                assert_eq!(is_handle_shape(h), v["shape"].as_bool().unwrap(), "{h:?}");
                assert_eq!(is_reserved_handle(h), v["res"].as_bool().unwrap(), "{h:?}");
                let err = validate_handle(h).err().map(|e| e.to_string());
                assert_eq!(err.as_deref(), v["err"].as_str(), "{h:?}");
            }
            n += 1;
        }
        assert!(n > 300, "{n}");
    }

    #[test]
    fn the_reserved_list_is_whole() {
        let want: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib-19-reserved.json"
        ))
        .unwrap();
        let mut got: Vec<&str> = RESERVED.iter().map(String::as_str).collect();
        got.sort_unstable();
        assert_eq!(serde_json::json!(got), want);
    }
}
