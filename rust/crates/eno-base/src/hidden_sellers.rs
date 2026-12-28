//! `src/lib/hidden-sellers.ts`; unit `shared:lib#19`, note `shared-lib-19.md`.
//!
//! Others also import `SELLER_ID_RE`. The rest of the module is the browser's.

use std::collections::HashSet;

/// The source of `SELLER_ID_RE`; [`is_seller_id`] is its test.
pub const SELLER_ID_RE: &str = "^[A-Za-z0-9_-]{1,64}$";

pub const HIDDEN_SELLERS_PARAM: &str = "xs";

pub const MAX_HIDDEN_IN_QUERY: i64 = 100;

#[must_use]
pub fn is_seller_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

#[must_use]
pub fn parse_hidden_sellers_param(v: Option<&str>) -> Vec<String> {
    let max = usize::try_from(MAX_HIDDEN_IN_QUERY).unwrap_or(0);
    let mut seen = HashSet::new();
    v.filter(|v| !v.is_empty())
        .into_iter()
        .flat_map(|v| v.split(','))
        .filter(|id| is_seller_id(id) && seen.insert(*id))
        .take(max)
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn as_typescript() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-19-hidden.jsonl").lines() {
            let v: Value = serde_json::from_str(line).unwrap();
            let got = parse_hidden_sellers_param(v["in"].as_str());
            assert_eq!(serde_json::json!(got), v["out"], "{}", v["in"]);
            n += 1;
        }
        assert!(n > 100, "{n}");
    }
}
