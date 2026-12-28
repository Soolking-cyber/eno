//! `src/lib/feed-model.ts`; unit `shared:lib#17`, note `shared-lib-17.md`.

use std::borrow::Cow;
use std::sync::LazyLock;

use js_compat::text::{is_space, to_lower_case, to_upper_case};
use regress::Regex;
use serde::Deserialize;

/// A pattern as the TypeScript holds it: `source` and `flags` of the compiled object.
#[derive(Deserialize)]
pub(crate) struct Pattern {
    source: String,
    flags: String,
}

/// A compiled pattern, matched on UTF-16 units as JavaScript counts them.
pub(crate) struct Compiled {
    re: Regex,
    unicode: bool,
}

impl Compiled {
    /// `None` only for a file that a test would refuse; it is logged.
    pub(crate) fn new(pattern: &Pattern) -> Option<Self> {
        match Regex::with_flags(&pattern.source, pattern.flags.as_str()) {
            Ok(re) => Some(Self {
                re,
                unicode: pattern.flags.contains('u'),
            }),
            Err(error) => {
                tracing::error!(%error, source = %pattern.source, "feed.json: pattern");
                None
            }
        }
    }

    /// The first `most` matches from the left, as a `g` pattern would find them.
    fn matches(&self, text: &[u16], most: usize) -> Vec<regress::Match> {
        if self.unicode {
            return self.re.find_from_utf16(text, 0).take(most).collect();
        }
        // Without `u` JavaScript never matches a letter outside ASCII to one inside it; this engine folds U+0131 to `i`, U+017F to `s`
        // and U+212A to `k`. No pattern names one, so they are shown to it as a unit that is no letter, no space and no digit.
        let folds = |unit: &u16| matches!(unit, 0x0131 | 0x017F | 0x212A);
        let text: Cow<'_, [u16]> = if text.iter().any(folds) {
            text.iter()
                .map(|unit| if folds(unit) { 1 } else { *unit })
                .collect()
        } else {
            Cow::Borrowed(text)
        };
        self.re.find_from_ucs2(&text, 0).take(most).collect()
    }

    pub(crate) fn first(&self, text: &[u16]) -> Option<regress::Match> {
        self.matches(text, 1).pop()
    }

    pub(crate) fn test(&self, text: &[u16]) -> bool {
        self.first(text).is_some()
    }

    /// `text.replace(this, with)`: every match for a `g` pattern, else the first. `with` holds no `$`.
    pub(crate) fn replace(&self, text: &[u16], with: &str, all: bool) -> Vec<u16> {
        let mut out = Vec::with_capacity(text.len());
        let mut done = 0;
        for found in self.matches(text, if all { usize::MAX } else { 1 }) {
            out.extend_from_slice(text.get(done..found.start()).unwrap_or_default());
            out.extend(with.encode_utf16());
            done = found.end();
        }
        out.extend_from_slice(text.get(done..).unwrap_or_default());
        out
    }
}

pub(crate) fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[derive(Default, Deserialize)]
struct Tables {
    patterns: Vec<Pattern>,
    case: Vec<(Pattern, String)>,
}

#[derive(Deserialize)]
struct File {
    model: Tables,
}

fn read_tables() -> serde_json::Result<Tables> {
    serde_json::from_str::<File>(include_str!("../../../contract/feed.json")).map(|file| file.model)
}

struct Models {
    patterns: Vec<Compiled>,
    case: Vec<(Compiled, String)>,
}

static MODELS: LazyLock<Models> = LazyLock::new(|| {
    let tables = read_tables().unwrap_or_else(|error| {
        tracing::error!(%error, "feed.json: model");
        Tables::default()
    });
    Models {
        patterns: tables.patterns.iter().filter_map(Compiled::new).collect(),
        case: tables
            .case
            .into_iter()
            .filter_map(|(head, canon)| Some((Compiled::new(&head)?, canon)))
            .collect(),
    }
});

/// `MODEL_CASE`: the first head that matches is spelled its maker's way; a model with none stays.
#[must_use]
pub fn canonical_head(model: &str) -> String {
    let text = units(model);
    for (head, canon) in &MODELS.case {
        if head.test(&text) {
            return String::from_utf16_lossy(&head.replace(&text, canon, false));
        }
    }
    model.to_owned()
}

/// `modelFor`: the model a product title names.
#[must_use]
pub fn model_for(name: &str) -> Option<String> {
    let text = units(name);
    for pattern in &MODELS.patterns {
        let Some(found) = pattern.first(&text) else {
            continue;
        };
        let group = found.group(1).and_then(|range| text.get(range))?;
        let raw = String::from_utf16_lossy(group);
        // `\s+` to one space, then `trim()`.
        let words: Vec<String> = raw
            .split(is_space)
            .filter(|word| !word.is_empty())
            .map(cased)
            .collect();
        return Some(canonical_head(&words.join(" ")));
    }
    None
}

/// `M3`, `SE` and `FE` in capitals, a number as it is, any other word with one capital.
fn cased(word: &str) -> String {
    let chip = matches!(word.as_bytes(), [b'M' | b'm', digit] if digit.is_ascii_digit());
    if chip || word.eq_ignore_ascii_case("se") || word.eq_ignore_ascii_case("fe") {
        return to_upper_case(word);
    }
    if word.starts_with(|c: char| c.is_ascii_digit()) {
        return word.to_owned();
    }
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        format!(
            "{}{}",
            to_upper_case(&first.to_string()),
            to_lower_case(chars.as_str())
        )
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    const CASES: &str = include_str!("../tests/fixtures/feed_model.jsonl");

    #[test]
    fn answers_as_the_typescript_does() {
        let mut count = 0;
        let mut named = 0;
        let full = std::env::var("ENO_FEED_FULL")
            .ok()
            .map(|dir| std::fs::read_to_string(format!("{dir}/feed_model.jsonl")).unwrap());
        for line in full.as_deref().unwrap_or(CASES).lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let text = case[0].as_str().unwrap();
            assert_eq!(model_for(text).as_deref(), case[1].as_str(), "{line}");
            assert_eq!(canonical_head(text), case[2].as_str().unwrap(), "{line}");
            count += 1;
            named += usize::from(!case[1].is_null());
        }
        assert!(count > 500 && named > 100, "{count} {named}");
    }

    /// `/[a-z]/i` and `\b` without `u` know ASCII letters only.
    #[test]
    fn long_s_and_kelvin_are_no_letters() {
        assert_eq!(model_for("Xiaomi 1\u{17f}").as_deref(), Some("Xiaomi 1"));
        assert_eq!(model_for("Redmi 9\u{212a}").as_deref(), Some("Redmi 9"));
        assert_eq!(model_for("AirPod\u{17f}"), None);
        assert_eq!(model_for("Redm\u{131} Note 13"), None);
        assert_eq!(model_for("X\u{131}aomi 14"), None);
        assert_eq!(model_for("\u{131}Phone 15"), None);
        assert_eq!(canonical_head("\u{131}phone 15"), "\u{131}phone 15");
    }

    /// Every unit against every ASCII letter, as a letter and as a class: `fold_ascii.json` holds what JavaScript matches, by flags.
    #[test]
    fn no_other_letter_folds_into_ascii() {
        let want: Value =
            serde_json::from_str(include_str!("../tests/fixtures/fold_ascii.json")).unwrap();
        let letters: Vec<String> = ('a'..='z').map(String::from).collect();
        for source in ["[a-z]".to_owned(), letters.join("|")] {
            for flags in ["i", "iu"] {
                let pattern = Pattern {
                    source: source.clone(),
                    flags: flags.to_owned(),
                };
                let letter = Compiled::new(&pattern).unwrap();
                let got: Vec<u16> = (0x80..0xD800).filter(|u| letter.test(&[*u])).collect();
                assert_eq!(serde_json::json!(got), want[flags], "{source} {flags}");
            }
        }
    }

    #[test]
    fn every_pattern_compiles() {
        let tables = read_tables().unwrap();
        assert_eq!(MODELS.patterns.len(), tables.patterns.len());
        assert_eq!(MODELS.patterns.len(), 9);
        assert_eq!(MODELS.case.len(), tables.case.len());
        assert_eq!(MODELS.case.len(), 9);
    }
}
