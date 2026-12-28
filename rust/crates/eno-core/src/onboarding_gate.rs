//! `src/lib/onboarding-gate.ts`; unit `shared:lib#35`, note `shared-lib-35.md`.
//!
//! `mayGateOnboarding` has only a browser caller and stays TypeScript (decision 9).
#![warn(unused, clippy::all, clippy::todo)]

/// Pages that keep their place across a sign-in: the teacher sign-up form and a classroom invitation. They record the account step
/// themselves, so the one-time chooser does not interrupt them, and a failed sign-in comes back to them.
///
/// ⛔ Exact paths, or one segment after the invitation's: an exemption from the account step must never widen by accident.
#[must_use]
pub fn resumes_in_place(pathname: Option<&str>) -> bool {
    let path = pathname.unwrap_or_default().trim_end_matches('/');
    path == "/teachers/join"
        || path
            .strip_prefix("/classroom/join/")
            .is_some_and(|code| !code.is_empty() && !code.contains('/'))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::resumes_in_place;

    /// `[path, resumesInPlace]`.
    fn replay(cases: &str) -> usize {
        for line in cases.lines() {
            let (path, expected): (String, bool) = serde_json::from_str(line).unwrap();
            assert_eq!(resumes_in_place(Some(&path)), expected, "{path:?}");
        }
        cases.lines().count()
    }

    #[test]
    fn as_in_typescript() {
        let cases = include_str!("../tests/fixtures/shared-lib-35-gate.jsonl");
        assert!(replay(cases) > 250);
        assert!(!resumes_in_place(None));
    }

    /// `SHARED_LIB_35_FULL`: the folder with the unpacked recordings (`oracle/full/*.gz`).
    #[test]
    #[ignore = "needs the full recording"]
    fn the_full_recording() {
        let folder = std::env::var("SHARED_LIB_35_FULL").unwrap();
        let cases = std::fs::read_to_string(format!("{folder}/gate.jsonl")).unwrap();
        assert!(replay(&cases) > 4000);
    }
}
