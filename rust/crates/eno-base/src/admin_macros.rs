//! `src/lib/admin-macros.ts`; unit `shared:lib#2`, note `shared-lib-2.md`.
//!
//! The messages staff can send a person, and the notice sent when a report is confirmed. The texts are the TypeScript's own, written
//! into `rust/contract/admin-macros.json` by `scripts/contract/export.ts`. `SCORE_PENDING` is a text of the admin page only.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;

/// The two languages the messages exist in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale2 {
    En,
    Vi,
}

/// Vietnamese only for a stored language of exactly `vi`; everyone else gets English.
#[must_use]
pub fn pick_locale(l: Option<&str>) -> Locale2 {
    if l == Some("vi") {
        Locale2::Vi
    } else {
        Locale2::En
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Macro {
    pub key: &'static str,
    pub label: &'static str,
    pub en: &'static str,
    pub vi: &'static str,
}

#[derive(Clone, Copy, Deserialize)]
struct Pair {
    en: &'static str,
    vi: &'static str,
}

impl Pair {
    fn get(self, l: Locale2) -> &'static str {
        match l {
            Locale2::En => self.en,
            Locale2::Vi => self.vi,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(bound(deserialize = "'de: 'static"))]
struct Notice {
    title: Pair,
    body: Pair,
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "'de: 'static"))]
struct File {
    macros: Vec<Macro>,
    #[serde(rename = "appealNotice")]
    appeal_notice: Notice,
}

/// `None` only if the file cannot be read; a test says it can.
static FILE: LazyLock<Option<File>> = LazyLock::new(|| {
    let text: &'static str = include_str!("../../../contract/admin-macros.json");
    serde_json::from_str(text).ok()
});

/// `MOD_MACROS`, in its order.
#[must_use]
pub fn mod_macros() -> &'static [Macro] {
    FILE.as_ref().map_or(&[], |f| f.macros.as_slice())
}

/// The text of the message `key` in the person's language; `None` for an unknown key.
#[must_use]
pub fn localized_macro(key: &str, locale: Option<&str>) -> Option<&'static str> {
    let m = mod_macros().iter().find(|m| m.key == key)?;
    Some(match pick_locale(locale) {
        Locale2::En => m.en,
        Locale2::Vi => m.vi,
    })
}

/// Title and body of `APPEAL_NOTICE`.
#[must_use]
pub fn appeal_notice(l: Locale2) -> (&'static str, &'static str) {
    FILE.as_ref().map_or(("", ""), |f| {
        (f.appeal_notice.title.get(l), f.appeal_notice.body.get(l))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn as_the_typescript_answers() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/admin_macros.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let locale = case["locale"].as_str();
            let picked = pick_locale(locale);
            assert_eq!(picked == Locale2::Vi, case["picked"] == "vi", "{line}");
            if let Some(key) = case["key"].as_str() {
                assert_eq!(
                    localized_macro(key, locale),
                    case["text"].as_str(),
                    "{line}"
                );
            }
            let (title, body) = appeal_notice(picked);
            assert_eq!(
                (title, body),
                (
                    case["title"].as_str().unwrap(),
                    case["body"].as_str().unwrap()
                ),
                "{line}"
            );
            n += 1;
        }
        assert!(n > 100, "{n}");
        assert_eq!(mod_macros().len(), 5);
    }
}
