//! `src/lib/lang-variant.ts`; unit `shared:lib#25`, note `shared-lib-25.md`.
//!
//! Which language the server renders for a request: the `lang` cookie, else the first language of `Accept-Language` the site has, else
//! English. The browser decides by the same rule (`language-context.tsx`); if the two part, the page changes under the reader.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::{number, text::trim};
use serde::{Deserialize, Serialize};

use crate::i18n_langs::{Language, match_language_tag};
use crate::lang_pinned::{ViPilot, folder_of};
use crate::languages::{LANGUAGE_CODES, language_of_code};

/// The two languages written by hand. Every other one gets the English page and is swapped in the browser, unless it has a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LangVariant {
    En,
    Vi,
}

impl LangVariant {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Vi => "vi",
        }
    }
}

pub const LANG_COOKIE: &str = "lang";

/// A browser's language tag as one of the site's languages: `zh-TW` is `zh-Hant`.
pub fn match_supported_language(raw: &str) -> Option<Language> {
    match_language_tag(Some(raw), &LANGUAGE_CODES).and_then(language_of_code)
}

/// The tags of an `Accept-Language` header, the most wanted first; equal ones as they stand. `q=0` means "not acceptable".
pub fn accept_language_order(h: Option<&str>) -> Vec<String> {
    let mut tags: Vec<(&str, f64)> = h
        .unwrap_or_default()
        .split(',')
        .filter_map(|part| {
            let mut fields = trim(part).split(';').map(trim);
            let tag = fields.next()?;
            let q = fields
                .find_map(|field| field.strip_prefix("q="))
                .map_or(1.0, number::from_text);
            (!tag.is_empty() && tag != "*" && q.is_finite() && q > 0.0).then_some((tag, q))
        })
        .collect();
    tags.sort_by(|a, b| b.1.total_cmp(&a.1));
    tags.into_iter().map(|(tag, _)| tag.to_owned()).collect()
}

pub fn lang_variant_for(cookie: Option<&str>, accept_language: Option<&str>) -> LangVariant {
    // Any language of the site counts as a choice; anything else in the cookie does not pin English.
    if let Some(chosen) = cookie.and_then(language_of_code) {
        return variant_of_language(chosen);
    }
    accept_language_order(accept_language)
        .iter()
        .find_map(|tag| match_supported_language(tag))
        .map_or(LangVariant::En, variant_of_language)
}

/// The public path of a rendered one: `/en/about` and a live folder's `/ko/about` are `/about`, `/vi` is `/`.
pub fn public_pathname<'a>(p: &'a str, lists: &ViPilot) -> &'a str {
    let Some(inner) = p.strip_prefix('/') else {
        return if p.is_empty() { "/" } else { p };
    };
    let first = inner.split('/').next().unwrap_or_default();
    let internal =
        matches!(first, "en" | "vi") || lists.folders.iter().any(|l| folder_of(*l) == first);
    match &inner[first.len()..] {
        _ if !internal => p,
        "" => "/",
        rest => rest,
    }
}

pub fn variant_of_language(lang: Language) -> LangVariant {
    match lang {
        Language::Vi => LangVariant::Vi,
        _ => LangVariant::En,
    }
}
