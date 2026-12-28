//! `src/lib/compliance/declaration.ts`; unit `area:seller#1`, note `area-seller-1.md`.
//!
//! What a person affirmed before the first photo of their document, and the fingerprint of that text. The texts are in
//! [`crate::compliance_declaration_text`].
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use eno_db::DbTime;
use sha2::{Digest, Sha256};

use crate::compliance_declaration_text::declaration;

/// Goes with the challenge to the row of the case.
#[derive(Clone, PartialEq, Eq)]
pub struct Affirmed {
    pub version: String,
    pub hash: String,
    pub declared_at: DbTime,
    /// As the edge gave it: the shared words for an address nobody knows are possible.
    pub ip: Option<String>,
}

/// Without the address.
impl fmt::Debug for Affirmed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Affirmed")
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

pub(crate) fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Of the id and both languages, whichever was on the page, so that anybody can work it out from the published text. `None`: no such version.
///
/// ⛔ The marks between are NUL, which no text holds. Another mark would make every stored affirmation look changed.
#[must_use]
pub fn declaration_hash(id: &str) -> Option<String> {
    let text = declaration(id)?;
    Some(sha256_hex(&format!(
        "{}\0{}\0{}",
        text.id, text.vi, text.en
    )))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// `oracle/challenge.ts`: every id with its hash. The names every JavaScript object has are "known" there; here they are not
    /// (DECISIONS-2 27).
    #[test]
    fn hashes_as_in_typescript() {
        let recorded = include_str!("../tests/fixtures/area-seller-1-challenge.jsonl");
        let hashes: Value = serde_json::from_str(recorded.lines().next().unwrap()).unwrap();
        let hashes = hashes["hashes"].as_array().unwrap();
        let (mut known, mut inherited) = (0, 0);
        for case in hashes {
            let (id, expected) = (case[0].as_str().unwrap(), case[1].as_str());
            if case[2] == true {
                inherited += 1;
                assert_eq!(declaration_hash(id), None, "{id}");
            } else {
                known += u32::from(expected.is_some());
                assert_eq!(declaration_hash(id).as_deref(), expected, "{id}");
            }
        }
        assert_eq!((known, inherited), (2, 12));
    }

    #[test]
    fn the_address_stays_out_of_logs() {
        let affirmed = Affirmed {
            version: "identity-v2".to_owned(),
            hash: "h".to_owned(),
            declared_at: DbTime::now(),
            ip: Some("203.0.113.7".to_owned()),
        };
        assert_eq!(
            format!("{affirmed:?}"),
            r#"Affirmed { version: "identity-v2", .. }"#
        );
    }
}
