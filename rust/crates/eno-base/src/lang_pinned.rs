//! `src/lib/lang-pinned.ts`; unit `shared:lib#25`, note `shared-lib-25.md`.
//!
//! The pages whose language is fixed by their address, not by the visitor: guides, `/vi` twins and language folders. The lists and the
//! patterns come from `contract/languages.json` and `contract/content-lists.json`, exported from the TypeScript.
//!
//! A path here is a public one without query: exact, lower case, no slash at the end. The functions that only the browser calls
//! (`pickerHref`, `pathInLanguage`, `pilotOnHost`, `hereVariant`, `hrefHere`) stay in TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use indexmap::IndexMap;
use js_compat::number::integer_to_radix;
use regress::Regex;
use serde::Deserialize;

use crate::i18n_langs::Language;
use crate::lang_variant::LangVariant;
use crate::languages::language_code;

/// A language that can have a folder: every one but English and Vietnamese.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FolderLang(Language);

impl FolderLang {
    pub fn of(l: Language) -> Option<Self> {
        (!matches!(l, Language::En | Language::Vi)).then_some(Self(l))
    }

    pub fn language(self) -> Language {
        self.0
    }
}

/// What a page renders in, the `[lang]` segment of its internal path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RenderLang {
    Variant(LangVariant),
    Folder(FolderLang),
}

impl RenderLang {
    /// `en`, `vi`, `ko`, `zh-hans`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Variant(variant) => variant.as_str(),
            Self::Folder(folder) => folder_of(folder),
        }
    }
}

/// The lists every function here is given, so that a test can ask with other ones. The default has none, which is the services edition.
#[derive(Clone, Debug, Default)]
pub struct ViPilot {
    /// Plain paths that are always English and have a `/vi` twin.
    pub live: Vec<String>,
    /// Twins that were withdrawn: their `/vi…` answers a redirect for good.
    pub retired: Vec<String>,
    /// Families with a `/vi` twin whose plain path follows the visitor's language.
    pub families: Vec<Regex>,
    pub retired_families: Vec<Regex>,
    /// Families where each row says which languages its page has.
    pub row_families: Vec<Regex>,
    /// The live language folders.
    pub folders: Vec<FolderLang>,
    /// Of those, the ones offered to search.
    pub indexed_folders: Vec<FolderLang>,
    /// For each folder the paths without a complete translation; a help answer is there as its [`folder_path_tag`].
    pub folder_missing: HashMap<FolderLang, HashSet<String>>,
}

/// A guide whose words are in one language, and the slug of the same guide in the other.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixedLang {
    pub lang: LangVariant,
    pub pair: Option<String>,
}

#[derive(Deserialize)]
struct Pattern {
    source: String,
    flags: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rules {
    folders: IndexMap<Language, String>,
    indexed_folders: Vec<Language>,
    folder_families: Vec<Pattern>,
    folder_exclude: Vec<Pattern>,
    vi_prefix_paths: Vec<String>,
    vi_retired_paths: Vec<String>,
    vi_twin_families: Vec<Pattern>,
    vi_retired_families: Vec<Pattern>,
    vi_row_families: Vec<Pattern>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Content {
    fixed_language_paths: IndexMap<String, FixedLang>,
    folder_missing: IndexMap<Language, HashSet<String>>,
    page_lists: Vec<Vec<String>>,
}

#[derive(Default)]
struct Contract {
    lists: ViPilot,
    /// Families with folder copies and no `/vi` twin: the English articles.
    folder_families: Vec<Regex>,
    /// Families with a `/vi` twin and no folder copies.
    folder_exclude: Vec<Regex>,
    fixed: IndexMap<String, FixedLang>,
}

fn read_contract() -> Result<Contract, String> {
    let rules: Rules = serde_json::from_str(include_str!("../../../contract/languages.json"))
        .map_err(|e| format!("languages.json: {e}"))?;
    let content: Content =
        serde_json::from_str(include_str!("../../../contract/content-lists.json"))
            .map_err(|e| format!("content-lists.json: {e}"))?;

    let compile = |patterns: &[Pattern]| -> Result<Vec<Regex>, String> {
        let one = |pattern: &Pattern| {
            // The exporter keeps long lists of page names apart.
            let mut source = pattern.source.clone();
            for (i, names) in content.page_lists.iter().enumerate() {
                source = source.replace(&format!("<page list {i}>"), &names.join("|"));
            }
            if source.contains("<page list ") {
                return Err(format!("{source}: no such list"));
            }
            Regex::with_flags(&source, pattern.flags.as_str()).map_err(|e| format!("{source}: {e}"))
        };
        patterns.iter().map(one).collect()
    };
    let folder = |l: Language| FolderLang::of(l).ok_or(format!("{l:?} has no folder"));

    Ok(Contract {
        lists: ViPilot {
            live: rules.vi_prefix_paths,
            retired: rules.vi_retired_paths,
            families: compile(&rules.vi_twin_families)?,
            retired_families: compile(&rules.vi_retired_families)?,
            row_families: compile(&rules.vi_row_families)?,
            folders: rules
                .folders
                .into_keys()
                .map(folder)
                .collect::<Result<_, _>>()?,
            indexed_folders: rules
                .indexed_folders
                .into_iter()
                .map(folder)
                .collect::<Result<_, _>>()?,
            folder_missing: content
                .folder_missing
                .into_iter()
                .map(|(l, paths)| Ok((folder(l)?, paths)))
                .collect::<Result<_, String>>()?,
        },
        folder_families: compile(&rules.folder_families)?,
        folder_exclude: compile(&rules.folder_exclude)?,
        fixed: content.fixed_language_paths,
    })
}

/// The files are compiled in and a test reads them, so the empty one is never served.
static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    read_contract().unwrap_or_else(|error| {
        tracing::error!(%error, "language rules");
        Contract::default()
    })
});

/// The lists of eno.vn, `VI_PILOT_MARKETPLACE` in TypeScript. `VI_PILOT` is the same: this server is the marketplace only (decision 1).
pub static VI_PILOT: LazyLock<ViPilot> = LazyLock::new(|| CONTRACT.lists.clone());

/// `LIVE_FOLDERS`, in the order every list of alternates follows.
pub fn live_folders() -> &'static [FolderLang] {
    &VI_PILOT.folders
}

/// `FIXED_LANG`: the guides at the root of the site, by slug.
pub fn fixed_lang() -> &'static IndexMap<String, FixedLang> {
    &CONTRACT.fixed
}

fn matches_one(path: &str, patterns: &[Regex]) -> bool {
    patterns.iter().any(|pattern| pattern.find(path).is_some())
}

fn listed(path: &str, paths: &[String]) -> bool {
    paths.iter().any(|known| known == path)
}

/// The folder of a language in an address: its code in lower case.
pub fn folder_of(l: FolderLang) -> &'static str {
    match l.0 {
        Language::ZhHans => "zh-hans",
        Language::ZhHant => "zh-hant",
        other => language_code(other),
    }
}

fn prefixed(folder: &str, plain: &str) -> String {
    match plain {
        "/" => format!("/{folder}"),
        _ => format!("/{folder}{plain}"),
    }
}

/// `/c/x` in a folder: `/ko/c/x`. Only writes the address; whether it exists says [`has_folder_twin`].
pub fn folder_path(lang: FolderLang, plain: &str) -> String {
    prefixed(folder_of(lang), plain)
}

/// `/c/x` in Vietnamese: `/vi/c/x`. Only writes the address; whether it exists says [`has_vi_twin`].
pub fn vi_twin_path(pathname: &str) -> String {
    prefixed("vi", pathname)
}

/// Whether this plain path has a `/vi` twin. The head, the sitemap and the links all ask this one.
pub fn has_vi_twin(path: &str, lists: &ViPilot) -> bool {
    listed(path, &lists.live) || matches_one(path, &lists.families)
}

/// Whether each row of this plain path's family has its own languages.
pub fn in_row_family(path: &str, lists: &ViPilot) -> bool {
    matches_one(path, &lists.row_families)
}

/// Whether `/vi` renders this plain path: a twin, or a page whose rows have their own languages.
fn serves_vi(path: &str, lists: &ViPilot) -> bool {
    has_vi_twin(path, lists) || in_row_family(path, lists)
}

/// Whether this folder renders the plain path: a copy, or a page whose rows have their own languages.
fn serves_folder(path: &str, lang: FolderLang, lists: &ViPilot) -> bool {
    has_folder_twin(path, lang, lists)
        || (lists.folders.contains(&lang) && in_row_family(path, lists))
}

/// A plain path that folders cover, whatever a language has translated.
fn in_folder_family(path: &str, lists: &ViPilot) -> bool {
    (has_vi_twin(path, lists) && !matches_one(path, &CONTRACT.folder_exclude))
        || matches_one(path, &CONTRACT.folder_families)
}

/// Whether this plain path has a copy in this language's folder: the folder is live, covers the path, and the translation is complete.
pub fn has_folder_twin(path: &str, lang: FolderLang, lists: &ViPilot) -> bool {
    if !lists.folders.contains(&lang) || !in_folder_family(path, lists) {
        return false;
    }
    lists.folder_missing.get(&lang).is_none_or(|missing| {
        !missing.contains(path)
            && !(path.starts_with("/help/") && missing.contains(&folder_path_tag(path)))
    })
}

/// Whether Google may index this folder's pages.
pub fn folder_indexed(lang: FolderLang, lists: &ViPilot) -> bool {
    lists.folders.contains(&lang) && lists.indexed_folders.contains(&lang)
}

/// The folders whose copy of this plain path may be offered to search, in the order of the live folders.
pub fn indexed_folder_twins(path: &str, lists: &ViPilot) -> Vec<FolderLang> {
    let offered = |l: &FolderLang| folder_indexed(*l, lists) && has_folder_twin(path, *l, lists);
    lists.folders.iter().copied().filter(offered).collect()
}

/// A help answer in `folder_missing` (FNV-1a over UTF-16), so that an address with a word eno.vn may not print is nowhere in the build.
pub fn folder_path_tag(p: &str) -> String {
    let hash = p.encode_utf16().fold(0x811c_9dc5_u32, |h, unit| {
        (h ^ u32::from(unit)).wrapping_mul(0x0100_0193)
    });
    format!("#{}", integer_to_radix(hash.into(), 36))
}

/// `/ko` and `/ko/c/x`, for this folder: the plain path.
fn plain_in<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    match path.strip_prefix('/')?.strip_prefix(folder)? {
        "" => Some("/"),
        // `/ko/` is not `/ko`: Next takes the slash away before anything asks.
        "/" => None,
        rest => rest.starts_with('/').then_some(rest),
    }
}

/// `/ko/c/x` of a live folder: its language and `/c/x`. Says nothing about whether that page has a copy.
pub fn folder_prefixed<'a>(path: &'a str, lists: &ViPilot) -> Option<(FolderLang, &'a str)> {
    lists
        .folders
        .iter()
        .find_map(|l| Some((*l, plain_in(path, folder_of(*l))?)))
}

/// `/vi/c/x`: `/c/x`. Says nothing about whether it has a twin.
fn vi_prefixed(path: &str) -> Option<&str> {
    plain_in(path, "vi")
}

/// A language's `hreflang`. Google does not take the three letters of Filipino.
pub fn hreflang_of(lang: &str) -> &str {
    match lang {
        "vi" => "vi-VN",
        "fil" => "tl",
        other => other,
    }
}

/// The alternates of a plain path, for its head and its sitemap entries: `en`, `vi-VN`, each folder copy that may be indexed, `x-default`.
/// None without a `/vi` twin. `at` makes a path absolute.
pub fn alternate_set(
    path: &str,
    at: impl Fn(&str) -> String,
    lists: &ViPilot,
) -> Option<Vec<(&'static str, String)>> {
    if !has_vi_twin(path, lists) {
        return None;
    }
    let mut set = vec![("en", at(path)), ("vi-VN", at(&vi_twin_path(path)))];
    set.extend(indexed_folder_twins(path, lists).into_iter().map(|l| {
        (
            hreflang_of(language_code(l.language())),
            at(&folder_path(l, path)),
        )
    }));
    set.push(("x-default", at(path)));
    Some(set)
}

/// The live folder that `s` names, by its code (`zh-Hans`) or its folder (`zh-hans`).
pub fn live_folder_of(s: &str, lists: &ViPilot) -> Option<FolderLang> {
    let named = |l: &FolderLang| language_code(l.language()) == s || folder_of(*l) == s;
    lists.folders.iter().copied().find(named)
}

/// The language a `[lang]` segment renders.
pub fn language_of_segment(seg: &str, lists: &ViPilot) -> Language {
    let folder = lists.folders.iter().find(|l| folder_of(**l) == seg);
    match (folder, seg) {
        (Some(folder), _) => folder.language(),
        (None, "vi") => Language::Vi,
        (None, _) => Language::En,
    }
}

/// What the proxy does with a path that does not follow the visitor's language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinnedRoute<'a> {
    Render {
        variant: RenderLang,
        internal_path: &'a str,
    },
    /// `temporary`: 307, the translation may come; else 308, the twin was withdrawn.
    Redirect { to: &'a str, temporary: bool },
}

/// One segment as these routes spell it: lower-case ASCII words joined by single hyphens.
fn is_segment(s: &str) -> bool {
    let is_word = |word: &str| {
        !word.is_empty()
            && word
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    };
    s.split('-').all(is_word)
}

/// `hub` itself or one page right under it.
fn is_in_library(path: &str, hub: &str) -> bool {
    path.strip_prefix(hub)
        .is_some_and(|rest| rest.is_empty() || rest.strip_prefix('/').is_some_and(is_segment))
}

fn fixed_guide(path: &str) -> Option<&'static FixedLang> {
    CONTRACT.fixed.get(path.strip_prefix('/')?)
}

/// The language a public path is pinned to and the path to render, a redirect, or none: the page follows the visitor (or is a 404).
pub fn pinned_route<'a>(path: &'a str, lists: &ViPilot) -> Option<PinnedRoute<'a>> {
    let render = |variant, internal_path| {
        Some(PinnedRoute::Render {
            variant,
            internal_path,
        })
    };
    if let Some((lang, plain)) = folder_prefixed(path, lists) {
        if serves_folder(plain, lang, lists) {
            return render(RenderLang::Folder(lang), plain);
        }
        // Not translated, or not any more: English for now. The address may be indexed, so no 404 and nothing for good.
        return in_folder_family(plain, lists).then_some(PinnedRoute::Redirect {
            to: plain,
            temporary: true,
        });
    }
    if let Some(plain) = vi_prefixed(path) {
        if serves_vi(plain, lists) {
            return render(RenderLang::Variant(LangVariant::Vi), plain);
        }
        let retired = listed(plain, &lists.retired) || matches_one(plain, &lists.retired_families);
        return retired.then_some(PinnedRoute::Redirect {
            to: plain,
            temporary: false,
        });
    }
    let variant = if listed(path, &lists.live)
        || is_in_library(path, "/guides")
        || is_in_library(path, "/price")
    {
        LangVariant::En
    } else if is_in_library(path, "/huong-dan") || is_in_library(path, "/gia") {
        LangVariant::Vi
    } else {
        fixed_guide(path)?.lang
    };
    render(RenderLang::Variant(variant), path)
}

/// The language a path is pinned to; none for a redirect.
pub fn pinned_variant(pathname: &str, lists: &ViPilot) -> Option<RenderLang> {
    match pinned_route(pathname, lists)? {
        PinnedRoute::Render { variant, .. } => Some(variant),
        PinnedRoute::Redirect { .. } => None,
    }
}

/// The public path of a pinned page in its other language, if it has one.
pub fn pinned_pair(pathname: &str, lists: &ViPilot) -> Option<String> {
    if let Some((lang, plain)) = folder_prefixed(pathname, lists) {
        return serves_folder(plain, lang, lists).then(|| plain.to_owned());
    }
    if let Some(plain) = vi_prefixed(pathname) {
        return serves_vi(plain, lists).then(|| plain.to_owned());
    }
    if listed(pathname, &lists.live) {
        return Some(vi_twin_path(pathname));
    }
    // A model's price page has the same slug in the other language.
    for (hub, other) in [("/gia", "/price"), ("/price", "/gia")] {
        if is_in_library(pathname, hub) {
            return Some(pathname.replacen(hub, other, 1));
        }
    }
    let pair = fixed_guide(pathname)?.pair.as_ref()?;
    Some(format!("/{pair}"))
}

/// The plain path of a `/vi` twin or a folder copy that exists; anything else as it is.
pub fn strip_vi_prefix<'a>(path: &'a str, lists: &ViPilot) -> &'a str {
    if let Some((lang, plain)) = folder_prefixed(path, lists)
        && serves_folder(plain, lang, lists)
    {
        return plain;
    }
    vi_prefixed(path)
        .filter(|plain| serves_vi(plain, lists))
        .unwrap_or(path)
}

/// Where a link points on a page in `variant` (a language code or a `[lang]` segment): into the same language where the target has a copy,
/// else as it is. Query and hash stay.
pub fn localized_href(href: &str, variant: &str, lists: &ViPilot) -> String {
    let unchanged = || href.to_owned();
    if !href.starts_with('/') || href.starts_with("//") {
        return unchanged();
    }
    let (path, rest) = href.split_at(href.find(['?', '#']).unwrap_or(href.len()));
    if let Some(folder) = live_folder_of(variant, lists) {
        if has_folder_twin(path, folder, lists) {
            return folder_path(folder, path) + rest;
        }
    } else if variant == "vi" && has_vi_twin(path, lists) {
        return vi_twin_path(path) + rest;
    }
    unchanged()
}

#[cfg(test)]
#[path = "lang_pinned_tests.rs"]
mod tests;
