//! `src/lib/copy-rules.ts`; unit `area:concierge#6`, note `area-concierge-6.md`.
//!
//! The wording runtime code refuses too: the retired trust claims and the words about teachers that wait for counsel. The
//! expressions are JavaScript's, in `rust/contract/copy-rules.json`. A list that cannot be read refuses everything.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use regress::{Flags, Regex};
use serde::Deserialize;

use crate::utils::no_odd_letters;

#[derive(Deserialize)]
struct Source {
    source: String,
    flags: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sources {
    retired_trust_claims: Vec<Source>,
    teachers_counsel_words: Source,
}

struct Rules {
    retired: Vec<Regex>,
    counsel: Regex,
}

static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    let read: Sources = serde_json::from_str(include_str!("../../../contract/copy-rules.json"))
        .inspect_err(|error| tracing::error!(%error, "copy-rules.json"))
        .ok()?;
    let compile = |s: &Source| {
        Regex::with_flags(&s.source, Flags::from(s.flags.as_str()))
            .inspect_err(|error| tracing::error!(%error, "a copy rule"))
            .ok()
    };
    Some(Rules {
        retired: read
            .retired_trust_claims
            .iter()
            .map(compile)
            .collect::<Option<_>>()?,
        counsel: compile(&read.teachers_counsel_words)?,
    })
});

/// `RETIRED_TRUST_CLAIMS.some((re) => re.test(s))`.
#[must_use]
pub fn retired_trust_claim(s: &str) -> bool {
    let s = no_odd_letters(s);
    RULES
        .as_ref()
        .is_none_or(|r| r.retired.iter().any(|re| re.find(&s).is_some()))
}

/// `TEACHERS_COUNSEL_WORDS.test(s)`.
#[must_use]
pub fn teachers_counsel_word(s: &str) -> bool {
    let s = no_odd_letters(s);
    RULES.as_ref().is_none_or(|r| r.counsel.find(&s).is_some())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn the_rules_answer_as_in_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/area-concierge-6-rules.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            let s = case[0].as_str().unwrap();
            assert_eq!(retired_trust_claim(s), case[1] == 1, "{line}");
            assert_eq!(teachers_counsel_word(s), case[2] == 1, "{line}");
            let first = RULES
                .as_ref()
                .unwrap()
                .retired
                .iter()
                .position(|re| re.find(s).is_some());
            assert_eq!(
                first.map_or(-1, |i| i as i64),
                case[3].as_i64().unwrap(),
                "{line}"
            );
            seen += 1;
        }
        assert!(seen > 500, "{seen}");
    }

    /// Each phrase with one letter changed to one that some rule of case ties to it: `ſ` is no `s` here, `Đ` is a `đ`.
    #[test]
    fn letters_that_fold_answer_as_in_typescript() {
        let (mut seen, mut wrong) = (0, Vec::new());
        for line in include_str!("../tests/fixtures/area-concierge-6-letters.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            let s = case[0].as_str().unwrap();
            if (retired_trust_claim(s), teachers_counsel_word(s)) != (case[1] == 1, case[2] == 1) {
                wrong.push(line);
            }
            seen += 1;
        }
        assert!(seen > 500, "{seen}");
        assert!(wrong.is_empty(), "{} of {seen}: {wrong:#?}", wrong.len());
    }
}
