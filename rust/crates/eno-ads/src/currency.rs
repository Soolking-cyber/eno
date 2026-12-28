//! `src/lib/ads/currency.ts`; unit `shared:lib/ads#3`, note `shared-lib_ads-3.md`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdCurrency {
    Usdc,
    Vnd,
}

pub fn ad_currency(asset: &str) -> AdCurrency {
    todo!()
}
