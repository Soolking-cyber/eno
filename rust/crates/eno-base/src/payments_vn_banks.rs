//! `src/lib/payments/vn-banks.ts`; unit `shared:lib/payments#1`, note `shared-lib_payments-1.md`.

use std::sync::LazyLock;

use js_compat::text;
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VnBank {
    /// The six digits of NAPAS that go into a `VietQR` code.
    pub bin: &'static str,
    /// What people call the bank.
    pub short: &'static str,
    /// The full legal name. Some have decomposed letters, as in the TypeScript.
    pub name: &'static str,
}

fn read_banks() -> serde_json::Result<Vec<VnBank>> {
    serde_json::from_str(include_str!("../../../contract/vn-banks.json"))
}

/// The file is compiled in and a test reads it, so the empty list is never served.
static BANKS: LazyLock<Vec<VnBank>> = LazyLock::new(|| {
    read_banks().unwrap_or_else(|error| {
        tracing::error!(%error, "vn-banks.json");
        Vec::new()
    })
});

/// `VN_BANKS`: the banks a NAPAS 247 transfer can reach, in the order of the TypeScript.
pub fn vn_banks() -> &'static [VnBank] {
    &BANKS
}

/// The bank with exactly these digits, spaces around them aside.
pub fn bank_by_bin(bin: Option<&str>) -> Option<&'static VnBank> {
    let bin = text::trim(bin?);
    vn_banks().iter().find(|bank| bank.bin == bin)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Bank {
        bin: String,
        short: String,
        name: String,
        name_utf8: String,
    }

    /// Written by `oracle/cases.ts` from the TypeScript.
    #[derive(Deserialize)]
    struct Cases {
        banks: Vec<Bank>,
        /// The input and the place of the answer in the list, -1 for none.
        bins: Vec<(Option<String>, i64)>,
        absent: Option<Bank>,
    }

    fn cases() -> Cases {
        let text = include_str!("../tests/fixtures/shared-lib_payments-1.json");
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn the_list_is_the_one_of_the_typescript_byte_for_byte() {
        assert_eq!(read_banks().unwrap(), vn_banks());
        let banks = cases().banks;
        assert_eq!((vn_banks().len(), banks.len()), (42, 42));
        for (ours, theirs) in vn_banks().iter().zip(&banks) {
            assert_eq!(ours.bin, theirs.bin);
            assert_eq!(ours.short, theirs.short);
            assert_eq!(ours.name, theirs.name);
            let hex: String = ours.name.bytes().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, theirs.name_utf8, "{}", ours.short);
        }
        let decomposed = vn_banks()
            .iter()
            .filter(|bank| text::nfc(bank.name) != bank.name);
        assert_eq!(decomposed.count(), 7);
    }

    #[test]
    fn a_bank_is_found_as_in_typescript() {
        let cases = cases();
        for (bin, at) in cases.bins {
            let theirs = usize::try_from(at).ok().map(|at| &vn_banks()[at]);
            assert_eq!(bank_by_bin(bin.as_deref()), theirs, "{bin:?}");
        }
        assert!(cases.absent.is_none());
    }
}
