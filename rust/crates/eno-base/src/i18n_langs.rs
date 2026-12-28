//! `src/lib/i18n/langs.ts`; unit `shared:lib/i18n#1`, note `shared-lib_i18n-1.md`.
//!
//! Others also import `LANGS`, `LANGUAGES`, `LISTING_LANGS`, `RTL_LANGS`. The lists and tables come from `rust/contract`
//! (`languages.json`, `i18n.json`); only the codes of the enum are written here, and a test holds them to the export.
//! `STAGED_LANGUAGES` and `STAGED_LANGS` are empty in TypeScript and have no caller, so they are not ported.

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

/// One row of the language picker.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LanguageRow {
    pub code: Language,
    pub label: String,
    pub native: String,
    pub name: String,
    pub locale: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lists {
    right_to_left: Vec<Language>,
    interface_only: Vec<Language>,
    listings: Vec<Language>,
    tag_table: TagTable,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TagTable {
    primary_alias: HashMap<String, String>,
    hant_regions: Vec<String>,
    fallback: HashMap<String, String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tables {
    languages: Vec<LanguageRow>,
    intl_locale: HashMap<String, String>,
    ui_only_listing_fallback: HashMap<String, Language>,
    every_language_from: i64,
    every_language_sellers: Vec<String>,
    match_language_tag_js: String,
}

/// The files are compiled in and a test reads them, so the empty tables are never served.
fn read<T: Default + serde::de::DeserializeOwned>(file: &str, json: &str) -> T {
    serde_json::from_str(json).unwrap_or_else(|error| {
        tracing::error!(%error, "{file}");
        T::default()
    })
}

static LISTS: LazyLock<Lists> = LazyLock::new(|| {
    read(
        "languages.json",
        include_str!("../../../contract/languages.json"),
    )
});
static TABLES: LazyLock<Tables> =
    LazyLock::new(|| read("i18n.json", include_str!("../../../contract/i18n.json")));

/// `LANGUAGES`.
pub static LANGUAGES: LazyLock<&'static [LanguageRow]> = LazyLock::new(|| &TABLES.languages);
pub static RTL_LANGS: LazyLock<&'static [Language]> = LazyLock::new(|| &LISTS.right_to_left);
/// The live languages whose listings are all translated.
pub static LISTING_LANGS: LazyLock<&'static [Language]> = LazyLock::new(|| &LISTS.listings);

/// `EVERY_LANGUAGE_FROM`, in milliseconds.
#[must_use]
pub fn every_language_from_ms() -> i64 {
    TABLES.every_language_from
}

/// `MATCH_LANGUAGE_TAG_JS`.
#[must_use]
pub fn match_language_tag_js() -> &'static str {
    &TABLES.match_language_tag_js
}

#[must_use]
pub fn is_ui_only(lang: Language) -> bool {
    LISTS.interface_only.contains(&lang)
}

/// `inEveryLanguage`: a time that is not a number leaves only the seller rule.
#[must_use]
pub fn in_every_language(at_ms: f64, seller_id: Option<&str>) -> bool {
    at_ms >= every_language_from_ms() as f64
        || seller_id.is_some_and(|id| {
            !id.is_empty() && TABLES.every_language_sellers.iter().any(|s| s == id)
        })
}

#[must_use]
pub fn listing_content_lang(l: &str) -> &str {
    match Language::from_code(l) {
        Some(lang) if is_ui_only(lang) => TABLES
            .ui_only_listing_fallback
            .get(l)
            .map_or("en", |fallback| fallback.as_str()),
        _ => l,
    }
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

/// A public route's `?lang`, only as one of the site's own codes.
#[must_use]
pub fn site_lang_param(raw: Option<&str>) -> Option<Language> {
    let lower = text::to_lower_case(text::trim(raw?));
    if lower.is_empty() {
        return None;
    }
    LANGS
        .into_iter()
        .find(|l| text::to_lower_case(l.as_str()) == lower)
}

fn mt_locale(l: Option<&str>) -> Option<&'static str> {
    l.and_then(|l| TABLES.intl_locale.get(l))
        .map(String::as_str)
}

/// One of the machine-translated languages: every live one but English and Vietnamese.
#[must_use]
pub fn is_mt_language(l: Option<&str>) -> bool {
    l.and_then(Language::from_code).is_some() && mt_locale(l).is_some()
}

#[must_use]
pub fn intl_locale<'a>(l: Option<&str>, en: &'a str, vi: &'a str) -> &'a str {
    if l == Some("vi") {
        return vi;
    }
    device_or_intl_locale(l).unwrap_or(en)
}

/// `None` where the caller keeps the device's own locale.
#[must_use]
pub fn device_or_intl_locale(l: Option<&str>) -> Option<&'static str> {
    if is_mt_language(l) {
        mt_locale(l)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use serde_json::{Value, json};

    use super::*;

    const RECORDED: &str = include_str!("../tests/fixtures/shared-lib_i18n-1-langs.jsonl");

    #[test]
    fn the_enum_is_the_exported_roster() {
        let supported: Value =
            serde_json::from_str(include_str!("../../../contract/languages.json")).unwrap();
        let codes: Vec<&str> = LANGS.iter().map(|l| l.as_str()).collect();
        assert_eq!(json!(codes), supported["supported"]);
        let rows: Vec<Language> = LANGUAGES.iter().map(|r| r.code).collect();
        assert_eq!(rows, LANGS);
        assert_eq!(RTL_LANGS.len(), 2);
        assert_eq!(LISTING_LANGS.len(), 11);
        for l in LANGS {
            assert_eq!(serde_json::to_value(l).unwrap(), l.as_str());
        }
    }

    #[test]
    fn answers_as_typescript() {
        let known: Vec<&'static str> = LANGS.iter().map(|l| l.as_str()).collect();
        let mut seen = 0;
        for line in RECORDED.lines() {
            let c: Value = serde_json::from_str(line).unwrap();
            let raw = c["in"].as_str();
            let out = &c["out"];
            let got = match c["f"].as_str().unwrap() {
                "tag" => json!(match_language_tag(raw, &known)),
                "tagHans" => json!(match_language_tag(raw, &["zh-Hans", "en"])),
                "param" => json!(site_lang_param(raw).map(Language::as_str)),
                "mt" => json!(is_mt_language(raw)),
                "intl" => json!(intl_locale(raw, "en-GB", "vi-VN")),
                "device" => json!(device_or_intl_locale(raw)),
                "listing" => json!(listing_content_lang(raw.unwrap())),
                "every" => json!(in_every_language(c["at"].as_f64().unwrap_or(f64::NAN), raw)),
                other => panic!("{other}"),
            };
            assert_eq!(&got, out, "{line}");
            seen += 1;
        }
        assert!(seen > 500, "{seen}");
    }
}
