//! `src/lib/api/acting-account.ts`: a write that waited out its undo window goes out as the account that tapped it, or not at all. The
//! browser names that account; a route answers 409 `account_changed` when the session belongs to another one by then.
#![warn(unused, clippy::all)]

use axum::http::HeaderMap;
use uuid::Uuid;

pub const ACTING_ACCOUNT_HEADER: &str = "x-eno-acting-account";

/// Whether the request names an account that is not the caller's. No name is no mismatch (the apps send none), and neither is a caller who
/// is signed out: the route's own 401 answers those.
#[must_use]
pub fn acting_account_mismatch(headers: &HeaderMap, caller: Option<Uuid>) -> bool {
    let mut named = headers.get_all(ACTING_ACCOUNT_HEADER).iter();
    let (Some(name), Some(caller)) = (named.next(), caller) else {
        return false;
    };
    // `Headers.get` joins two of them with a comma, which is nobody's id.
    named.next().is_some() || !name.is_empty() && *name != *caller.to_string()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Case {
        named: Vec<String>,
        caller: Option<Uuid>,
        differs: bool,
    }

    #[test]
    fn the_same_answers_as_typescript() {
        let cases = include_str!("../tests/fixtures/acting-account.jsonl");
        assert!(cases.lines().count() > 20);
        for line in cases.lines() {
            let case: Case = serde_json::from_str(line).unwrap();
            let mut headers = HeaderMap::new();
            for name in &case.named {
                headers.append(ACTING_ACCOUNT_HEADER, name.parse().unwrap());
            }
            assert_eq!(
                acting_account_mismatch(&headers, case.caller),
                case.differs,
                "{line}"
            );
        }
    }
}
