//! `src/lib/teachers/card-proof.ts`; unit `shared:lib/teachers#1`, note `shared-lib_teachers-1.md`.
//!
//! The server's half: which facts of a teacher's row its card may print. The browser writes the line (`teacherProofLine`,
//! `teacherSubjectNames`). A row's other tokens say where the teacher will teach, so the column never leaves whole.

use crate::facet_tokens::parse_facet_tokens;

/// Best first. `other-cert` is never proof.
const CERT_RANK: [&str; 7] = [
    "delta",
    "celta",
    "pgce",
    "tefl",
    "tesol",
    "teaching-license",
    "tkt",
];

/// Under a year is no proof.
const BANDS: [&str; 4] = ["1-3-years", "3-5-years", "5-10-years", "over-10-years"];

const HIGH_DEGREES: [&str; 2] = ["phd", "master"];

const BACHELOR: &str = "bachelor";

/// Best first. General English and "other language" say nothing: nearly everybody has them.
const SUBJECTS: [&str; 6] = [
    "ielts",
    "cambridge",
    "business-english",
    "toefl-toeic",
    "stem",
    "phonics",
];

/// The two strongest facts a teacher states: best certificate, experience, PhD or Master's, second certificate, Bachelor's.
/// `None` when nothing is printable; the caller then leaves the key out.
pub fn teacher_proof_facts(tokens: Option<&str>) -> Option<Vec<&'static str>> {
    proof_of(&parse_facet_tokens(tokens))
}

/// The two subjects that tell one teacher from the next.
pub fn teacher_subject_facts(tokens: Option<&str>) -> Option<Vec<&'static str>> {
    subjects_of(&parse_facet_tokens(tokens))
}

fn has(pairs: &[(&str, &str)], key: &str, value: &str) -> bool {
    pairs.contains(&(key, value))
}

/// The first value of `key`, in the order of the tokens, that is one of `known`.
fn first(pairs: &[(&str, &str)], key: &str, known: &[&'static str]) -> Option<&'static str> {
    let values = pairs.iter().filter(|(k, _)| *k == key);
    values
        .filter_map(|(_, value)| known.iter().find(|name| *name == value))
        .next()
        .copied()
}

fn proof_of(pairs: &[(&str, &str)]) -> Option<Vec<&'static str>> {
    let mut certs = CERT_RANK.into_iter().filter(|c| has(pairs, "cert", c));
    let facts = [
        certs.next(),
        first(pairs, "experience", &BANDS),
        first(pairs, "degree", &HIGH_DEGREES),
        certs.next(),
        first(pairs, "degree", &[BACHELOR]),
    ];
    two(facts.into_iter().flatten())
}

fn subjects_of(pairs: &[(&str, &str)]) -> Option<Vec<&'static str>> {
    two(SUBJECTS.into_iter().filter(|s| has(pairs, "subject", s)))
}

fn two(facts: impl Iterator<Item = &'static str>) -> Option<Vec<&'static str>> {
    let facts: Vec<_> = facts.take(2).collect();
    (!facts.is_empty()).then_some(facts)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::teachers_cover::recorded;

    /// On the pairs as TypeScript's `parseFacetTokens` read them.
    #[test]
    fn as_the_typescript_chooses() {
        let cases = recorded("proof");
        assert!(cases.len() > 80);
        for case in cases {
            let out = &case["out"];
            let pairs: Vec<(&str, &str)> = out["pairs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (p[0].as_str().unwrap(), p[1].as_str().unwrap()))
                .collect();
            assert_eq!(json!(proof_of(&pairs)), out["proof"], "{case}");
            assert_eq!(json!(subjects_of(&pairs)), out["subjects"], "{case}");
        }
    }

    #[test]
    fn from_the_stored_column() {
        for case in recorded("proof") {
            let tokens = case["in"].as_str();
            let out = &case["out"];
            assert_eq!(json!(teacher_proof_facts(tokens)), out["proof"], "{case}");
            assert_eq!(
                json!(teacher_subject_facts(tokens)),
                out["subjects"],
                "{case}"
            );
        }
    }
}
