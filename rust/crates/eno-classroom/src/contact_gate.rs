//! `src/lib/classroom/contact-gate.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.
//!
//! No contact detail reaches a learner's ears, not over several sentences either: a reply is spoken sentence by sentence, so each new
//! one is checked together with all that was said.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::phone::contains_phone_number;
use eno_base::publish_guard::contains_contact_info;
use regress::Regex;

/// A phone number has ten, a year four.
const MAX_SPOKEN_DIGITS: usize = 8;

/// `None` never happens, a test reads it; then nothing would be spoken.
static DIGIT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::with_flags(r"\p{Nd}", "u").ok());

/// May `next` be spoken after `said`?
#[must_use]
pub fn may_be_spoken(said: &[String], next: &str) -> bool {
    may_be_spoken_by(said, next, |text| {
        contains_phone_number(text) || contains_contact_info(text)
    })
}

fn may_be_spoken_by(said: &[String], next: &str, has_contact: impl Fn(&str) -> bool) -> bool {
    if has_contact(next) {
        return false;
    }
    let all: String = said.iter().flat_map(|s| [s.as_str(), " "]).collect();
    let all = all + next;
    if has_contact(&all) {
        return false;
    }
    DIGIT
        .as_ref()
        .is_some_and(|digit| digit.find_iter(&all).count() <= MAX_SPOKEN_DIGITS)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::HashMap;

    use serde_json::Value;

    use super::*;

    const CASES: &str = include_str!("../tests/fixtures/shared-lib_classroom-1-spoken.jsonl");

    fn each(mut check: impl FnMut(&[String], &str, &Value)) {
        let mut seen = 0;
        for line in CASES.lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            let said: Vec<String> = serde_json::from_value(case["said"].clone()).unwrap();
            check(&said, case["next"].as_str().unwrap(), &case);
            seen += 1;
        }
        assert!(seen > 200, "{seen}");
    }

    /// `texts` holds what the two screens of the TypeScript said of each text they were asked about.
    #[test]
    fn as_the_typescript_decides() {
        each(|said, next, case| {
            let texts: HashMap<String, bool> =
                serde_json::from_value(case["texts"].clone()).unwrap();
            let ours = may_be_spoken_by(said, next, |text| texts[text]);
            assert_eq!(case["may"], ours, "{case}");
        });
    }

    #[test]
    fn as_the_typescript_decides_with_the_real_screens() {
        each(|said, next, case| assert_eq!(case["may"], may_be_spoken(said, next), "{case}"));
    }

    #[test]
    fn a_digit_is_what_javascript_calls_one() {
        let recorded = include_str!("../tests/fixtures/shared-lib_classroom-1-digits.json");
        let theirs: Vec<(u32, u32)> = serde_json::from_str(recorded).unwrap();
        let digit = DIGIT.as_ref().unwrap();
        let mut ours: Vec<(u32, u32)> = Vec::new();
        for c in '\0'..=char::MAX {
            if digit.find(c.encode_utf8(&mut [0; 4])).is_some() {
                let c = u32::from(c);
                match ours.last_mut() {
                    Some(last) if last.1 + 1 == c => last.1 = c,
                    _ => ours.push((c, c)),
                }
            }
        }
        assert_eq!(ours, theirs);
    }
}
