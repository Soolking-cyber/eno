//! `src/lib/kyc/on-verified.ts`; unit `area:admin-identity#1`, note `area-admin-identity-1.md`.
//!
//! The wallet that an approval opens on eno.forum. eno.vn has no settlement layer: `walletGate` answers `skipped_edition` before it reads
//! anything, and that answer is all there is here (decisions 1 and 18).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::log::log_info;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::payments_crossmint::CrossmintConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WalletOutcome {
    SkippedEdition,
}

impl WalletOutcome {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SkippedEdition => "skipped_edition",
        }
    }
}

#[derive(Clone, Debug)]
pub enum WalletGate {
    Blocked(WalletOutcome),
    /// Has no values: see [`CrossmintConfig`].
    Open(CrossmintConfig),
}

#[must_use]
pub const fn wallet_gate() -> WalletGate {
    WalletGate::Blocked(WalletOutcome::SkippedEdition)
}

/// After an approval. Writes the line that the TypeScript writes and never fails.
pub fn provision_within_budget(profile: Uuid) -> WalletOutcome {
    let WalletGate::Blocked(outcome) = wallet_gate();
    log_info("wallet provisioning outcome", context(profile, outcome));
    outcome
}

fn context(profile: Uuid, outcome: WalletOutcome) -> Map<String, Value> {
    Map::from_iter([
        ("at".to_owned(), "kyc.provision".into()),
        ("profileId".to_owned(), profile.to_string().into()),
        ("wallet".to_owned(), outcome.as_str().into()),
    ])
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// `oracle/pure.ts`: the three functions of the TypeScript answer this, and the third writes one line with these keys.
    #[test]
    fn eno_vn_opens_no_wallet() {
        let profile = Uuid::from_u128(1);
        let WalletGate::Blocked(outcome) = wallet_gate();
        assert_eq!(outcome, WalletOutcome::SkippedEdition);
        assert_eq!(provision_within_budget(profile), outcome);
        assert_eq!(
            serde_json::to_string(&context(profile, outcome)).unwrap(),
            r#"{"at":"kyc.provision","profileId":"00000000-0000-0000-0000-000000000001","wallet":"skipped_edition"}"#
        );
    }
}
