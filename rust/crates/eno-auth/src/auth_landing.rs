//! `src/lib/auth-landing.ts`; unit `shared:lib#6`, note `shared-lib-6.md`.
//!
//! Where a sign-in lands: the path of a `next`, and the landing of one that failed. `next` has been through `safe_next_path`.

#![warn(unused, clippy::all, clippy::todo)]

use eno_core::onboarding_gate::resumes_in_place;
use js_compat::url::{Query, encode_component};
use url::Url;

const AUTH_ERROR: &str = "auth_error";

/// Without query and hash; empty when it cannot be read.
#[must_use]
pub fn next_pathname(next: &str) -> String {
    let base = Url::parse("http://next.invalid");
    let url = base.and_then(|base| base.join(next));
    url.map_or_else(|_| String::new(), |url| url.path().to_owned())
}

/// `next` with its query changed.
///
/// ⛔ The path stays as it is written: read as an address, `/a/..//evil.com` would become `//evil.com`, another site. A path that
/// starts like one is refused here again.
fn with_query(next: &str, change: impl FnOnce(&mut Query)) -> String {
    let (rest, hash) = next.split_at(next.find('#').unwrap_or(next.len()));
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    if !path.starts_with('/') || path.starts_with("//") || path.starts_with("/\\") {
        return "/".to_owned();
    }
    let mut query = Query::parse(query);
    change(&mut query);
    if query.is_empty() {
        format!("{path}{hash}")
    } else {
        format!("{path}?{query}{hash}")
    }
}

/// Where a failed sign-in lands: the home page with `?auth_error=`, or the page itself when it keeps its place, so that a refused
/// sign-in never throws a filled form away.
#[must_use]
pub fn auth_failure_path(next: &str, kind: &str) -> String {
    failure_path(next, kind, |path| resumes_in_place(Some(path)))
}

fn failure_path(next: &str, kind: &str, resumes_in_place: impl Fn(&str) -> bool) -> String {
    if resumes_in_place(&next_pathname(next)) {
        with_query(next, |query| query.set(AUTH_ERROR, kind))
    } else {
        format!("/?{AUTH_ERROR}={}", encode_component(kind))
    }
}

/// `next` without the error of an earlier try, which the page would show over a sign-in that worked.
#[must_use]
pub fn without_auth_error(next: &str) -> String {
    if next.contains(AUTH_ERROR) {
        with_query(next, |query| query.delete(AUTH_ERROR))
    } else {
        next.to_owned()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// The lines of `oracle/landing.ts` for one function: `[function, input, answer]`. `SHARED_LIB_6_FULL=<folder>` takes the
    /// unpacked full recording.
    pub(crate) fn recorded(function: &str) -> Vec<(Value, Value)> {
        let small = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
        let folder = std::env::var("SHARED_LIB_6_FULL").unwrap_or_else(|_| small.to_owned());
        let text = std::fs::read_to_string(format!("{folder}/shared-lib-6-landing.jsonl")).unwrap();
        let cases = text.lines().map(|line| {
            let mut case: Value = serde_json::from_str(line).unwrap();
            (case[0].take(), case[1].take(), case[2].take())
        });
        let cases = cases.filter(|(name, ..)| name == function);
        cases.map(|(_, given, answer)| (given, answer)).collect()
    }

    #[test]
    fn a_landing_is_typescripts() {
        let cases = recorded("landing");
        assert!(cases.len() >= 150, "{}", cases.len());
        for (given, answer) in cases {
            let [next, kind] = [0, 1].map(|i| given[i].as_str().unwrap());
            // Whether the page keeps its place is recorded too: the rule is another file's.
            let keeps = answer[3].as_bool().unwrap();
            let ours = json!([
                next_pathname(next),
                failure_path(next, kind, |_| keeps),
                without_auth_error(next),
                keeps
            ]);
            assert_eq!(ours, answer, "{given}");
        }
    }

    #[test]
    fn a_failure_lands_as_in_typescript() {
        for (given, answer) in recorded("landing") {
            let [next, kind] = [0, 1].map(|i| given[i].as_str().unwrap());
            assert_eq!(answer[1], json!(auth_failure_path(next, kind)), "{given}");
        }
    }
}
