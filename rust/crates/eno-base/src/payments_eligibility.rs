//! `src/lib/payments/eligibility.ts`; unit `shared:lib/payments#1`, note `shared-lib_payments-1.md`.
//!
//! Only the country codes: the KYC review reads them. The rules for settling a trade run on the services edition alone and are not here.

use std::sync::LazyLock;

fn read_codes() -> serde_json::Result<Vec<&'static str>> {
    serde_json::from_str(include_str!("../../../contract/iso-alpha3.json"))
}

/// The file is compiled in and a test reads it, so the empty list is never served.
static CODES: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    read_codes().unwrap_or_else(|error| {
        tracing::error!(%error, "iso-alpha3.json");
        Vec::new()
    })
});

/// `ISO_ALPHA3`: the ISO 3166-1 alpha-3 codes, in the order of the TypeScript.
pub fn iso_alpha3() -> &'static [&'static str] {
    &CODES
}

/// `ISO_ALPHA3.has(c)`: exact, so the caller trims and upper-cases first.
pub fn is_iso_alpha3(c: &str) -> bool {
    CODES.contains(&c)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::Deserialize;

    /// Written by `oracle/cases.ts` from the TypeScript.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Cases {
        /// Every text from AAA to ZZZ that the TypeScript knows.
        three_letters: Vec<String>,
        codes: Vec<(String, bool)>,
    }

    fn cases() -> Cases {
        let text = include_str!("../tests/fixtures/shared-lib_payments-1.json");
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn the_list_is_the_one_of_the_typescript() {
        assert_eq!(read_codes().unwrap(), iso_alpha3());
        assert_eq!(iso_alpha3().len(), 249);
        // Both ascend: no code is there twice, and the order is kept.
        assert_eq!(iso_alpha3(), cases().three_letters);
    }

    #[test]
    fn every_three_letters_answer_as_in_typescript() {
        let known = cases().three_letters;
        for n in 0..26_u32.pow(3) {
            let letter = |n: u32| char::from_u32(u32::from(b'A') + n % 26).unwrap();
            let code: String = [letter(n / 676), letter(n / 26), letter(n)]
                .iter()
                .collect();
            assert_eq!(is_iso_alpha3(&code), known.contains(&code), "{code}");
        }
    }

    #[test]
    fn nothing_is_trimmed_or_upper_cased() {
        for (code, known) in cases().codes {
            assert_eq!(is_iso_alpha3(&code), known, "{code:?}");
        }
    }
}
