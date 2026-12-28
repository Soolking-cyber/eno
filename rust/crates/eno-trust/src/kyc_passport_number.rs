//! `src/lib/kyc/passport-number.ts`: the shape of a passport number, the same for the form, the submission and the review.

use js_compat::text;

/// A passport number as a person types it, or `None` when it cannot be one. Deliberately loose (4 to 22 letters and digits): a reviewer
/// reading the photo is the check.
#[must_use]
pub fn passport_number_shape(raw: Option<&str>) -> Option<String> {
    // Upper case comes first, as in TypeScript: `ß` becomes `SS` and passes.
    let number: String = text::to_upper_case(raw?)
        .chars()
        .filter(|c| !text::is_space(*c) && !matches!(c, '<' | '-'))
        .collect();
    let fits = (4..=22).contains(&number.len())
        && number
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    fits.then_some(number)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::passport_number_shape;
    use crate::kyc_identity::iso_nationality;

    /// `oracle/pure.ts`: function, input, answer. `KYC_WORDS` names the full recording.
    #[test]
    fn every_word_gets_the_answer_of_the_typescript() {
        type Case = (String, Option<String>, Option<String>);
        let text = std::env::var("KYC_WORDS").map_or_else(
            |_| include_str!("../tests/fixtures/shared-lib_kyc-1-words.json").to_owned(),
            |path| std::fs::read_to_string(path).unwrap(),
        );
        let cases: Vec<Case> = serde_json::from_str(&text).unwrap();
        assert!(cases.len() > 900);
        for (what, raw, answer) in &cases {
            let got = match what.as_str() {
                "shape" => passport_number_shape(raw.as_deref()),
                _ => iso_nationality(raw.as_deref()).map(str::to_owned),
            };
            assert_eq!(&got, answer, "{what} {raw:?}");
        }
    }
}
