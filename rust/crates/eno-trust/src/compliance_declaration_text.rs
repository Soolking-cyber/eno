//! `src/lib/compliance/declaration-text.ts`; unit `shared:lib/compliance#1`, note `shared-lib_compliance-1.md`.
//!
//! What a seller declares. A published version never changes: its hash stands in the rows of those who agreed to it.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_db::DbTime;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclarationVersion {
    pub id: String,
    pub effective: String,
    pub vi: String,
    pub en: String,
}

#[derive(Deserialize)]
struct Texts {
    declarations: Vec<DeclarationVersion>,
}

/// Compiled in, and a test reads it. Without it no declaration is known, so nobody can agree to an empty text.
static DECLARATIONS: LazyLock<Vec<DeclarationVersion>> = LazyLock::new(|| {
    serde_json::from_str::<Texts>(include_str!("../../../contract/compliance-texts.json"))
        .map(|texts| texts.declarations)
        .map_err(|error| tracing::error!(%error, "compliance-texts.json"))
        .unwrap_or_default()
});

pub const CURRENT_DECLARATION: &str = "identity-v2";

/// `DECLARATIONS`, oldest first.
#[must_use]
pub fn declarations() -> &'static [DeclarationVersion] {
    &DECLARATIONS
}

#[must_use]
pub fn declaration(id: &str) -> Option<&'static DeclarationVersion> {
    DECLARATIONS.iter().find(|version| version.id == id)
}

/// What `derive_verification` reads of a row.
pub trait VerificationFacts {
    fn status(&self) -> &str;
    fn decided_at(&self) -> Option<DbTime>;
    fn document_expires_at(&self) -> Option<DbTime>;
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// The hashes `declaration.test.ts` holds: SHA-256 of the id and both texts with NUL between.
    #[test]
    fn the_published_texts() {
        let hash = |id: &str| {
            let d = declaration(id).unwrap();
            let digest = Sha256::digest(format!("{}\0{}\0{}", d.id, d.vi, d.en));
            digest
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        };
        assert_eq!(
            hash("identity-v1"),
            "1a9b09c072ac0e7cd21be506b16dfc8dabda72c66b9273abdcab542b4b6f8364"
        );
        assert_eq!(
            hash(CURRENT_DECLARATION),
            "6559994fb51aa2bf22c1e3c5c1914503b53cb04f54f28a93aeb0f15288ce8fb7"
        );
        assert_eq!(declarations().len(), 2);
        assert!(declaration("identity-v3").is_none());
    }
}
