//! `src/components/teachers/language-list.ts`; unit `shared:lib/teachers#1` (decision 55), note `shared-lib_teachers-1.md`.
//!
//! The languages a teacher can pick. A row stores the authored English name ("Bengali"), a reader sees Intl's ("Bangla"), recorded with the
//! live image's Bun on Linux in `rust/contract/teacher-names.json`. The picker's own search (`languageSearchNames`,
//! `COMMON_LANGUAGE_CODES`) stays in the browser.

use std::borrow::Cow;
use std::sync::LazyLock;

use js_compat::text::{to_lower_case, trim};
use serde::Deserialize;

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageEntry {
    pub code: &'static str,
    /// The stored name.
    pub name: &'static str,
    /// Other names it answers to.
    pub also: Vec<&'static str>,
    /// `languageLabel(code, 'en')`
    pub en: &'static str,
    /// `languageLabel(code, 'vi')`
    pub vi: &'static str,
}

#[derive(Deserialize)]
// The file is compiled in, so what it lends is for ever.
#[serde(bound(deserialize = "'de: 'static"))]
struct Tables {
    languages: Vec<LanguageEntry>,
}

fn read_languages() -> serde_json::Result<Vec<LanguageEntry>> {
    let text = include_str!("../../../contract/teacher-names.json");
    serde_json::from_str::<Tables>(text).map(|tables| tables.languages)
}

/// The common ones first, then A to Z. The file is compiled in and a test reads it, so the empty list is never served.
pub static LANGUAGES: LazyLock<Vec<LanguageEntry>> = LazyLock::new(|| {
    read_languages().unwrap_or_else(|error| {
        tracing::error!(%error, "teacher-names.json");
        Vec::new()
    })
});

fn entry_of(stored: &str) -> Option<&'static LanguageEntry> {
    let name = to_lower_case(trim(stored));
    LANGUAGES.iter().find(|l| to_lower_case(l.name) == name)
}

/// The stored (English) name of a code; an unknown code comes back as it is.
pub fn language_stored_name(code: &str) -> &str {
    LANGUAGES
        .iter()
        .find(|l| l.code == code)
        .map_or(code, |l| l.name)
}

/// The code a stored name stands for, in any case.
pub fn language_code_of(stored: &str) -> Option<&'static str> {
    entry_of(stored).map(|l| l.code)
}

/// A stored value as the reader sees it: a language of the list in Vietnamese or English, anything else (old free text) as typed.
/// The server asks for no other language.
pub fn stored_language_label(stored: &str, vi: bool) -> Cow<'_, str> {
    Cow::Borrowed(match entry_of(stored) {
        Some(language) if vi => language.vi,
        Some(language) => language.en,
        None => stored,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_read() {
        assert_eq!(read_languages().unwrap().len(), 79);
        for language in LANGUAGES.iter() {
            assert_eq!(language_code_of(language.name), Some(language.code));
            assert_eq!(language_stored_name(language.code), language.name);
        }
    }

    /// Recorded in Bun 1.5.0 on Linux.
    #[test]
    fn stored_names_as_the_reader_sees_them() {
        for (stored, en, vi) in [
            ("Korean", "Korean", "Tiếng Hàn"),
            (" kOREAN\u{feff}", "Korean", "Tiếng Hàn"),
            ("Bengali", "Bangla", "Tiếng Bangla"),
            ("Bangla", "Bangla", "Bangla"),
            ("Tagalog", "Tagalog", "Tagalog"),
            ("Hebrew", "Hebrew", "Tiếng Do Thái"),
            ("Tiếng Hàn ", "Tiếng Hàn ", "Tiếng Hàn "),
            ("", "", ""),
        ] {
            assert_eq!(stored_language_label(stored, false), en, "{stored:?}");
            assert_eq!(stored_language_label(stored, true), vi, "{stored:?}");
        }
        assert_eq!(language_code_of("Klingon"), None);
        assert_eq!(language_stored_name("tlh"), "tlh");
    }
}
