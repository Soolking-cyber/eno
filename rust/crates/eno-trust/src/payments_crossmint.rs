//! `src/lib/payments/crossmint.ts`; unit `area:admin-identity#3`, note `area-admin-identity-3.md`.
//!
//! Deliberately without code: decision 1 ports neither the wallet adapter nor its marketplace stub. eno.vn has no settlement layer,
//! `next.config.ts` keeps the adapter out of its build, and `on-verified.ts` answers `skipped_edition` before it asks for a configuration.
//! The server starts only as the marketplace (decision 18), so nothing here can be needed.

/// A type without values: `WalletGate::Open` can be named but never built, so no code can open a wallet.
#[derive(Clone, Debug)]
pub enum CrossmintConfig {}

#[cfg(test)]
mod tests {
    use crate::kyc_on_verified::{WalletGate, WalletOutcome};

    /// Compiles only while `Open` cannot exist: there is no arm for it.
    fn closed(gate: WalletGate) -> WalletOutcome {
        match gate {
            WalletGate::Blocked(outcome) => outcome,
        }
    }

    /// `skipped_edition` is what the TypeScript answers on a marketplace build (`oracle/gate.ts`).
    #[test]
    fn a_wallet_gate_is_always_closed() {
        assert_eq!(
            closed(WalletGate::Blocked(WalletOutcome::SkippedEdition)),
            WalletOutcome::SkippedEdition
        );
    }
}
