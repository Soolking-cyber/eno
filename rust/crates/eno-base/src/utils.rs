//! `src/lib/utils.ts`; unit `shared:lib#64`, note `shared-lib-64.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::borrow::Cow;
use std::sync::LazyLock;

use js_compat::text::{is_space, to_upper_case, trim, utf16_truncate};
use regress::Regex;

pub const BRAND_BLUE: &str = "#0060df";

struct Rules {
    suffix: Regex,
    letter: Regex,
    initial: Regex,
    virama: Regex,
}

/// `None` only if one does not compile; a test says they do.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    let rule = |source: &str, flags: &str| Regex::with_flags(source, flags).ok();
    Some(Rules {
        suffix: rule(r"^(jr|sr|ii|iii|iv)\.?$", "i")?,
        letter: rule(r"[\p{L}\p{N}]", "u")?,
        // Thai and Lao write some vowels before the consonant they follow: the consonant is the initial.
        initial: rule(r"(?![\u0E40-\u0E44\u0EC0-\u0EC4])[\p{L}\p{N}]\p{M}*", "u")?,
        virama: rule(
            r"[\u094D\u09CD\u0A4D\u0ACD\u0B4D\u0BCD\u0C4D\u0CCD\u0D4D\u0DCA\u0E3A\u1039\u103A\u17D2]+$",
            "u",
        )?,
    })
});

/// The text for a pattern with `i` and without `u`. There JavaScript lets no letter outside ASCII stand for one inside it, but the `regress`
/// crate takes `ſ`, `ı` and the Kelvin sign for `s`, `i` and `k`. Each gives way to a sign of the same length in bytes that is no letter
/// either, so every place in the text stays where it is.
#[must_use]
pub fn no_odd_letters(text: &str) -> Cow<'_, str> {
    const ODD: [char; 3] = ['ſ', 'ı', '\u{212a}'];
    if !text.contains(ODD) {
        return Cow::Borrowed(text);
    }
    let plain = |c| match c {
        'ſ' | 'ı' => '¤',
        '\u{212a}' => '€',
        other => other,
    };
    Cow::Owned(text.chars().map(plain).collect())
}

/// The first letter of the first and of the last word, for a picture without a photo; `?` when there is none.
#[must_use]
pub fn get_initials(name: Option<&str>) -> String {
    initials(name.unwrap_or("")).unwrap_or_else(|| "?".to_owned())
}

fn initials(name: &str) -> Option<String> {
    let rules = RULES.as_ref()?;
    let mut words: Vec<&str> = trim(name)
        .split(is_space)
        .filter(|word| rules.letter.find(word).is_some())
        .collect();
    if words.len() > 2
        && words
            .last()
            .is_some_and(|w| rules.suffix.find(&no_odd_letters(w)).is_some())
    {
        words.pop();
    }
    let first_of = |text: &str| Some(rules.initial.find(text)?.as_str(text).to_owned());
    let initial = |word: &str| {
        let initial = first_of(word).unwrap_or_default();
        rules.virama.replace(&initial, "")
    };
    let up = |initial: String| first_of(&to_upper_case(&initial)).unwrap_or(initial);
    let (first, rest) = words.split_first()?;
    let mut out = up(initial(first));
    if let Some(last) = rest.last() {
        out.push_str(&up(initial(last)));
    }
    (!out.is_empty()).then_some(out)
}

/// The first two characters of the part before the `@`, then stars. Half of an emoji becomes U+FFFD (decision 24).
#[must_use]
pub fn mask_email_handle(email: Option<&str>) -> Option<String> {
    let local = email?.split('@').next().filter(|local| !local.is_empty())?;
    Some(format!("{}***", utf16_truncate(local, 2)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// `oracle/pure.ts` asked the TypeScript. `SHARED_LIB_64_FULL` is the folder of the full recording.
    #[test]
    fn as_typescript() {
        let full = std::env::var("SHARED_LIB_64_FULL").ok();
        let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/names.jsonl")).unwrap());
        let kept = include_str!("../tests/fixtures/shared-lib-64-names.jsonl");
        let mut compared = 0;
        for line in full.as_deref().unwrap_or(kept).lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let asked = case["a"].as_str();
            let got = if case["f"] == "mask" {
                mask_email_handle(asked)
            } else {
                Some(get_initials(asked))
            };
            assert_eq!(got.as_deref(), case["out"].as_str(), "{line}");
            compared += 1;
        }
        assert!(compared > 1000, "{compared}");
    }
}
