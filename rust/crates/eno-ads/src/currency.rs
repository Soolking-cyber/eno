//! `src/lib/ads/currency.ts`; unit `shared:lib/ads#3`, note `shared-lib_ads-3.md`.
//!
//! A `ListingAd` paid with x402 has its `amount` in millionths of a USDC, one paid by bank transfer in whole đồng. ⛔ Every figure made of
//! `amount` is told in the currency of its row.
#![warn(unused, clippy::all, clippy::todo)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdCurrency {
    Usdc,
    Vnd,
}

/// `asset` of the row: `VND`, or the address of the token's contract.
#[must_use]
pub fn ad_currency(asset: &str) -> AdCurrency {
    if asset == "VND" {
        AdCurrency::Vnd
    } else {
        AdCurrency::Usdc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_word_is_dong() {
        assert_eq!(ad_currency("VND"), AdCurrency::Vnd);
        for asset in [
            "USDC",
            "vnd",
            "",
            " VND",
            "0x036CbD53842c5426634e7929541eC2318f3dCF7e",
        ] {
            assert_eq!(ad_currency(asset), AdCurrency::Usdc, "{asset}");
        }
    }
}
