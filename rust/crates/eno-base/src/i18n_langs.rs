//! `src/lib/i18n/langs.ts`; unit `shared:lib/i18n#1`, note `shared-lib_i18n-1.md`.
//!
//! `matchLanguageTag`, the codes of the languages and `isUiOnly` so far. The tables come from `rust/contract/languages.json`; only
//! the codes of the enum are written here, and a test holds them to the export.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::sync::LazyLock;

use js_compat::text;
use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "en")]
    En,
    #[serde(rename = "vi")]
    Vi,
    #[serde(rename = "zh-Hans")]
    ZhHans,
    #[serde(rename = "zh-Hant")]
    ZhHant,
    #[serde(rename = "ko")]
    Ko,
    #[serde(rename = "ja")]
    Ja,
    #[serde(rename = "ru")]
    Ru,
    #[serde(rename = "km")]
    Km,
    #[serde(rename = "ms")]
    Ms,
    #[serde(rename = "th")]
    Th,
    #[serde(rename = "fr")]
    Fr,
    #[serde(rename = "hi")]
    Hi,
    #[serde(rename = "fil")]
    Fil,
    #[serde(rename = "id")]
    Id,
    #[serde(rename = "lo")]
    Lo,
    #[serde(rename = "de")]
    De,
    #[serde(rename = "pl")]
    Pl,
    #[serde(rename = "ta")]
    Ta,
    #[serde(rename = "es")]
    Es,
    #[serde(rename = "my")]
    My,
    #[serde(rename = "tr")]
    Tr,
    #[serde(rename = "ar")]
    Ar,
    #[serde(rename = "he")]
    He,
}

/// The TypeScript's server-side alias of `Language`.
pub type Lang = Language;
/// `Language | StagedLanguage`, and no language is staged.
pub type AnyLanguage = Language;

/// Every language, in the roster's order.
pub const LANGS: [Language; 23] = {
    use Language::{
        Ar, De, En, Es, Fil, Fr, He, Hi, Id, Ja, Km, Ko, Lo, Ms, My, Pl, Ru, Ta, Th, Tr, Vi,
        ZhHans, ZhHant,
    };
    [
        En, Vi, ZhHans, ZhHant, Ko, Ja, Ru, Km, Ms, Th, Fr, Hi, Fil, Id, Lo, De, Pl, Ta, Es, My,
        Tr, Ar, He,
    ]
};

impl Language {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Vi => "vi",
            Self::ZhHans => "zh-Hans",
            Self::ZhHant => "zh-Hant",
            Self::Ko => "ko",
            Self::Ja => "ja",
            Self::Ru => "ru",
            Self::Km => "km",
            Self::Ms => "ms",
            Self::Th => "th",
            Self::Fr => "fr",
            Self::Hi => "hi",
            Self::Fil => "fil",
            Self::Id => "id",
            Self::Lo => "lo",
            Self::De => "de",
            Self::Pl => "pl",
            Self::Ta => "ta",
            Self::Es => "es",
            Self::My => "my",
            Self::Tr => "tr",
            Self::Ar => "ar",
            Self::He => "he",
        }
    }

    /// The language with exactly this code.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        LANGS.into_iter().find(|l| l.as_str() == code)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lists {
    interface_only: Vec<Language>,
    tag_table: TagTable,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TagTable {
    primary_alias: HashMap<String, String>,
    hant_regions: Vec<String>,
    fallback: HashMap<String, String>,
}

/// The file is compiled in and a test reads it, so the empty table is never served.
static LISTS: LazyLock<Lists> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/languages.json")).unwrap_or_else(|error| {
        tracing::error!(%error, "languages.json");
        Lists::default()
    })
});

#[must_use]
pub fn is_ui_only(lang: Language) -> bool {
    LISTS.interface_only.contains(&lang)
}

/// A browser or OS language tag to one of `known`.
#[must_use]
pub fn match_language_tag(raw: Option<&str>, known: &[&'static str]) -> Option<&'static str> {
    let table = &LISTS.tag_table;
    let lower = text::to_lower_case(text::trim(raw.unwrap_or_default())).replace('_', "-");
    let parts: Vec<&str> = lower.split('-').collect();
    let head = parts.first().copied().filter(|h| !h.is_empty())?;
    let code = if head == "zh" || head == "yue" {
        if parts.contains(&"hant") {
            "zh-Hant"
        } else if parts.contains(&"hans") {
            "zh-Hans"
        } else if head == "yue"
            || parts
                .iter()
                .any(|p| table.hant_regions.iter().any(|r| r == p))
        {
            "zh-Hant"
        } else {
            "zh-Hans"
        }
    } else {
        table.primary_alias.get(head).map_or(head, String::as_str)
    };
    let find = |code: &str| known.iter().copied().find(|k| *k == code);
    find(code).or_else(|| table.fallback.get(code).and_then(|f| find(f)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use serde_json::{Value, json};

    use super::*;

    const RECORDED: &str = include_str!("../tests/fixtures/shared-lib_i18n-1-langs.jsonl");

    /// The codes the recorded answers choose from, those of the page at `/app`.
    const KNOWN: [&str; 23] = [
        "en", "vi", "zh-Hans", "zh-Hant", "ko", "ja", "ru", "km", "ms", "th", "fr", "hi", "fil",
        "id", "lo", "de", "pl", "ta", "es", "my", "tr", "ar", "he",
    ];

    #[test]
    fn the_codes_are_those_of_the_export() {
        let file: Value =
            serde_json::from_str(include_str!("../../../contract/languages.json")).unwrap();
        assert_eq!(json!(LANGS.map(Language::as_str)), file["supported"]);
        assert_eq!(json!(LANGS), file["supported"]);
        assert_eq!(json!(LISTS.interface_only), file["interfaceOnly"]);
        assert!(!LISTS.interface_only.is_empty());
        assert_eq!(Language::from_code("zh-Hant"), Some(Language::ZhHant));
        assert_eq!(Language::from_code("zh"), None);
    }

    #[test]
    fn answers_as_typescript() {
        let file: Value =
            serde_json::from_str(include_str!("../../../contract/languages.json")).unwrap();
        assert_eq!(json!(KNOWN), file["supported"]);
        let mut seen = 0;
        for line in RECORDED.lines() {
            let c: Value = serde_json::from_str(line).unwrap();
            let raw = c["in"].as_str();
            let got = match c["f"].as_str().unwrap() {
                "tag" => json!(match_language_tag(raw, &KNOWN)),
                "tagHans" => json!(match_language_tag(raw, &["zh-Hans", "en"])),
                other => panic!("{other}"),
            };
            assert_eq!(got, c["out"], "{line}");
            seen += 1;
        }
        assert!(seen > 300, "{seen}");
    }
}
