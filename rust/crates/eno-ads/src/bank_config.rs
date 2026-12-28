//! `src/lib/ads/bank-config.ts`; unit `shared:lib/ads#1`, note `shared-lib_ads-1.md`.
//!
//! The account that ads are paid to, from the server's settings, and the code a payer scans. The code is drawn here, never by a service.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use aws_lc_rs::{error::Unspecified, rand};
use eno_base::{payments_vn_banks::bank_by_bin, qr_svg::qr_svg};
use eno_rules::vietqr::{self, Target};
use js_compat::text;

/// ACB
const DEFAULT_BIN: &str = "970416";
/// Without O and 0, I and 1. 32 letters, so that the low five bits of a random byte choose evenly.
const REFERENCE_LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const QR_SIZE: u32 = 220;

#[derive(Clone, PartialEq, Eq)]
pub struct BankConfig {
    pub bin: &'static str,
    pub bank_name: &'static str,
    pub account: String,
    pub account_name: String,
}

/// The account number is for the payer's own order, not for a log.
impl fmt::Debug for BankConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BankConfig")
            .field("bank_name", &self.bank_name)
            .finish_non_exhaustive()
    }
}

/// `ADS_BANK_BIN`, `ADS_BANK_ACCOUNT` and `ADS_BANK_ACCOUNT_NAME`. `None`, so nothing is sold, when one is missing or malformed.
pub fn bank_config(env: &impl Fn(&str) -> Option<String>) -> Option<BankConfig> {
    let set = |name: &str| env(name).filter(|value| !value.is_empty());
    let bin = set("ADS_BANK_BIN");
    let bank = bank_by_bin(Some(bin.as_deref().unwrap_or(DEFAULT_BIN)))?;
    let account = set("ADS_BANK_ACCOUNT")?;
    let account = text::trim(&account);
    // What the code would refuse is never offered.
    Target::new(bank.bin, account).ok()?;
    let name = set("ADS_BANK_ACCOUNT_NAME")?;
    let words: Vec<&str> = name
        .split(text::is_space)
        .filter(|word| !word.is_empty())
        .collect();
    let account_name = words.join(" ");
    (2..=70)
        .contains(&text::utf16_len(&account_name))
        .then(|| BankConfig {
            bin: bank.bin,
            bank_name: bank.short,
            account: account.to_owned(),
            account_name,
        })
}

/// A fresh reference, as `ENOAD 7K3F9Q`: what a bank keeps of a memo.
///
/// # Errors
/// When the system has no random bytes.
pub fn new_ad_reference() -> Result<String, Unspecified> {
    let mut bytes = [0; 6];
    rand::fill(&mut bytes)?;
    Ok(reference_of(bytes))
}

fn reference_of(bytes: [u8; 6]) -> String {
    let letter = |byte: u8| char::from(REFERENCE_LETTERS[usize::from(byte & 31)]);
    format!("ENOAD {}", bytes.map(letter).iter().collect::<String>())
}

#[derive(Clone, PartialEq, Eq)]
pub struct BankQr {
    pub payload: String,
    pub svg: String,
}

/// Both hold the account number.
impl fmt::Debug for BankQr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BankQr")
    }
}

/// The `VietQR` code that asks for `amount_vnd` with the reference as its memo. `None` when no bank would take it.
#[must_use]
pub fn bank_qr(c: &BankConfig, amount_vnd: i64, reference: &str) -> Option<BankQr> {
    let target = Target::new(c.bin, text::trim(&c.account)).ok()?;
    let amount = u64::try_from(amount_vnd).ok()?;
    let memo = vietqr::memo(&text::nfd(reference));
    let payload = vietqr::payload(&target, amount, &memo).ok()?;
    let svg = qr_svg(&payload, Some(QR_SIZE), None, true)?;
    Some(BankQr { payload, svg })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use aws_lc_rs::digest::{SHA256, digest};
    use js_compat::json;
    use serde_json::{Value, json};

    use super::*;
    use crate::{
        answer::{PENDING_MESSAGE, PaymentRefusal, book_failure_message, whole_hours},
        bank_periods::{BANK_AWAITING, BANK_CANCELLED, BANK_ORDER_DAYS, BankPeriod},
    };

    pub(crate) fn sha(text: &str) -> String {
        let hash = digest(&SHA256, text.as_bytes());
        hash.as_ref().iter().map(|b| format!("{b:02x}")).collect()
    }

    fn text(v: &Value) -> Option<String> {
        v.as_str().map(str::to_owned)
    }

    /// Every line was calculated by the TypeScript: `oracle/pure.ts`. `ENO_ADS_PURE_FULL`: a longer recording instead of the kept one.
    #[test]
    fn as_in_typescript() {
        let kept = include_str!("../tests/fixtures/shared-lib_ads-1-pure.jsonl");
        let full = std::env::var("ENO_ADS_PURE_FULL").ok();
        let full = full.map(|path| std::fs::read_to_string(path).unwrap());
        let cases = full.as_deref().unwrap_or(kept);
        let mut seen = 0;
        for line in cases.lines() {
            let case: Value = json::parse(line).unwrap();
            let (of, want) = (&case[1], &case[2]);
            let got = match case[0].as_str().unwrap() {
                "config" => bank_config(&|name| text(&of[name])).map_or(Value::Null, |c| {
                    json!([c.bin, c.bank_name, c.account, c.account_name])
                }),
                "qr" => {
                    let config = BankConfig {
                        bin: bank_by_bin(of[0].as_str()).unwrap().bin,
                        bank_name: "",
                        account: text(&of[1]).unwrap(),
                        account_name: String::new(),
                    };
                    let qr = bank_qr(&config, of[2].as_i64().unwrap(), of[3].as_str().unwrap());
                    qr.map_or(Value::Null, |qr| {
                        json!([qr.payload, qr.svg.len(), sha(&qr.svg)])
                    })
                }
                "reference" => {
                    let bytes: Vec<u8> = serde_json::from_value(of.clone()).unwrap();
                    json!(reference_of(bytes.try_into().unwrap()))
                }
                "hours" => json!(whole_hours(of.as_i64().unwrap() as i32)),
                "invalid" => json!(book_failure_message(PaymentRefusal::Invalid(
                    of.as_str().unwrap()
                ))),
                "failed" => json!(book_failure_message(PaymentRefusal::Failed(
                    of.as_str().unwrap()
                ))),
                "period" => {
                    let period = of.as_str().and_then(BankPeriod::parse);
                    period.map_or(Value::Null, |p| {
                        json!([p, p.days(), p.price_vnd(), p.seconds()])
                    })
                }
                "constants" => json!([
                    PENDING_MESSAGE,
                    BankPeriod::ALL,
                    BANK_ORDER_DAYS,
                    BANK_AWAITING,
                    BANK_CANCELLED
                ]),
                other => unreachable!("{other}"),
            };
            assert_eq!(got, *want, "{line}");
            seen += 1;
        }
        assert!(seen > 300, "{seen}");
    }

    #[test]
    fn references_are_random_and_need_no_cleaning() {
        let all: Vec<String> = (0..2000).map(|_| new_ad_reference().unwrap()).collect();
        let mut letters = std::collections::BTreeSet::new();
        for reference in &all {
            assert_eq!(vietqr::memo(reference), *reference);
            letters.extend(reference.bytes().skip("ENOAD ".len()));
        }
        assert_eq!(letters.len(), REFERENCE_LETTERS.len());
        let distinct: std::collections::HashSet<&String> = all.iter().collect();
        assert!(distinct.len() > 1997);
    }

    #[test]
    fn nothing_prints_the_account() {
        let env = |name: &str| match name {
            "ADS_BANK_ACCOUNT" => Some("0000000000".to_owned()),
            "ADS_BANK_ACCOUNT_NAME" => Some("CONG TY TNHH ENO".to_owned()),
            _ => None,
        };
        let config = bank_config(&env).unwrap();
        let qr = bank_qr(&config, 99_000, "ENOAD 7K3F9Q").unwrap();
        assert!(!format!("{config:?}{qr:?}").contains("0000000000"));
    }
}
