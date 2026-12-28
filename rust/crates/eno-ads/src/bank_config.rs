//! `src/lib/ads/bank-config.ts`; unit `shared:lib/ads#1`, note `shared-lib_ads-1.md`.

#[derive(Clone, Debug)]
pub struct BankConfig {
    pub bin: &'static str,
    pub bank_name: &'static str,
    pub account: String,
    pub account_name: String,
}

pub fn bank_config(env: &impl Fn(&str) -> Option<String>) -> Option<BankConfig> {
    todo!()
}

pub fn new_ad_reference() -> String {
    todo!()
}

#[derive(Clone, Debug)]
pub struct BankQr {
    pub payload: String,
    pub svg: String,
}

pub fn bank_qr(c: &BankConfig, amount_vnd: i64, reference: &str) -> Option<BankQr> {
    todo!()
}
