//! `src/lib/languages.ts`; unit `shared:lib#25`, note `shared-lib-25.md`.
//!
//! The names and locales come from `contract/language-names.json`, exported from the TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;
use serde::de::{IntoDeserializer, value};
use serde_json::Value;

use crate::i18n_langs::Language;

#[derive(Deserialize)]
struct Row {
    code: Language,
    name: String,
    locale: String,
}

fn read_table() -> serde_json::Result<Vec<Row>> {
    serde_json::from_str(include_str!("../../../contract/language-names.json"))
}

/// The file is compiled in and a test reads it, so the empty table is never served.
static TABLE: LazyLock<Vec<Row>> = LazyLock::new(|| {
    read_table().unwrap_or_else(|error| {
        tracing::error!(%error, "language-names.json");
        Vec::new()
    })
});

/// `LANGUAGE_CODES`, which is also `LANGS`: every language of the site, in the order of its pickers.
pub static LANGUAGE_CODES: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| TABLE.iter().map(|row| language_code(row.code)).collect());

/// The code as the TypeScript and the `lang` cookie spell it: `zh-Hans`.
pub fn language_code(l: Language) -> &'static str {
    match l {
        Language::En => "en",
        Language::Vi => "vi",
        Language::ZhHans => "zh-Hans",
        Language::ZhHant => "zh-Hant",
        Language::Ko => "ko",
        Language::Ja => "ja",
        Language::Ru => "ru",
        Language::Km => "km",
        Language::Ms => "ms",
        Language::Th => "th",
        Language::Fr => "fr",
        Language::Hi => "hi",
        Language::Fil => "fil",
        Language::Id => "id",
        Language::Lo => "lo",
        Language::De => "de",
        Language::Pl => "pl",
        Language::Ta => "ta",
        Language::Es => "es",
        Language::My => "my",
        Language::Tr => "tr",
        Language::Ar => "ar",
        Language::He => "he",
    }
}

/// The language with exactly this code; a tag such as `ko-KR` or `KO` is none.
pub fn language_of_code(code: &str) -> Option<Language> {
    let code: value::StrDeserializer<'_, value::Error> = code.into_deserializer();
    Language::deserialize(code).ok()
}

pub fn is_language(v: &Value) -> Option<Language> {
    language_of_code(v.as_str()?)
}

fn row(l: Language) -> Option<&'static Row> {
    TABLE.iter().find(|row| row.code == l)
}

/// The English name: "Simplified Chinese".
pub fn language_name(l: Language) -> &'static str {
    row(l).map_or("English", |row| row.name.as_str())
}

pub fn locale_for_language(l: Language) -> &'static str {
    row(l).map_or("en-GB", |row| row.locale.as_str())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_table_is_the_contract_s_languages_in_their_order() {
        let table = read_table().unwrap();
        let contract: Value =
            serde_json::from_str(include_str!("../../../contract/languages.json")).unwrap();
        assert_eq!(json!(*LANGUAGE_CODES), contract["supported"]);
        assert_eq!(table.len(), 23);
        for row in &table {
            let code = language_code(row.code);
            assert_eq!(json!(row.code), json!(code));
            assert_eq!(is_language(&json!(code)), Some(row.code));
            assert_eq!(language_name(row.code), row.name);
            assert_eq!(locale_for_language(row.code), row.locale);
        }
        assert_eq!(
            language_name(Language::ZhHant),
            "Traditional Chinese (Taiwan)"
        );
        assert_eq!(locale_for_language(Language::Ar), "ar");
    }

    #[test]
    fn only_an_exact_code_is_a_language() {
        for not in [
            json!("ko-KR"),
            json!("KO"),
            json!("zh-hans"),
            json!("zh"),
            json!(" en"),
            json!(""),
            json!("constructor"),
            json!(null),
            json!(1),
            json!(["en"]),
            json!({ "en": 1 }),
        ] {
            assert_eq!(is_language(&not), None, "{not}");
        }
    }
}
