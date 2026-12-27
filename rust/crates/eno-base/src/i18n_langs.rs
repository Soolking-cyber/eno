//! `src/lib/i18n/langs.ts`; unit `shared:lib/i18n#1`, note `shared-lib_i18n-1.md`.
//!
//! Only `matchLanguageTag` so far. Its table comes from `rust/contract/languages.json`.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::sync::LazyLock;

use js_compat::text;
use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lists {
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
