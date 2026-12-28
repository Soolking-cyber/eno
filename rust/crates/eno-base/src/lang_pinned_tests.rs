//! `lang_pinned.rs` and `lang_variant.rs` against answers recorded from the TypeScript.
#![allow(clippy::unwrap_used, clippy::panic, clippy::type_complexity)]

use serde_json::{Value, json};

use super::*;
use crate::lang_variant::{
    LANG_COOKIE, accept_language_order, lang_variant_for, match_supported_language, public_pathname,
};
use crate::languages::language_of_code;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Spec {
    live: Vec<String>,
    retired: Vec<String>,
    families: bool,
    retired_families: bool,
    folders: Vec<Language>,
    indexed: Vec<Language>,
    missing: HashMap<Language, HashSet<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Fixture {
    specs: HashMap<String, Spec>,
    paths: Vec<Vec<Value>>,
    links: Vec<(String, String, Vec<Option<String>>)>,
    segments: Vec<(String, String, Option<String>, String, String, bool)>,
    tags: Vec<(String, String)>,
    order: Vec<(Option<String>, Vec<String>)>,
    tag_rows: Vec<(String, Option<String>)>,
    chosen: Vec<(Option<String>, Option<String>, String)>,
}

fn fixture() -> Fixture {
    serde_json::from_str(include_str!("../tests/fixtures/shared-lib-25-lang.json")).unwrap()
}

fn folders(languages: &[Language]) -> Vec<FolderLang> {
    let of = |l: &Language| FolderLang::of(*l).unwrap();
    languages.iter().map(of).collect()
}

fn lists(spec: &Spec) -> ViPilot {
    let families = |on: bool| {
        if on {
            VI_PILOT.families.clone()
        } else {
            Vec::new()
        }
    };
    let missing =
        |(l, paths): (&Language, &HashSet<String>)| (FolderLang::of(*l).unwrap(), paths.clone());
    ViPilot {
        live: spec.live.clone(),
        retired: spec.retired.clone(),
        families: families(spec.families),
        retired_families: families(spec.retired_families),
        row_families: Vec::new(),
        folders: folders(&spec.folders),
        indexed_folders: folders(&spec.indexed),
        folder_missing: spec.missing.iter().map(missing).collect(),
    }
}

fn all_lists(fixture: &Fixture) -> HashMap<String, ViPilot> {
    let named = |(name, spec): (&String, &Spec)| (name.clone(), lists(spec));
    fixture.specs.iter().map(named).collect()
}

fn code(l: FolderLang) -> &'static str {
    language_code(l.language())
}

fn codes(folders: &[FolderLang]) -> String {
    let codes: Vec<&str> = folders.iter().map(|l| code(*l)).collect();
    codes.join(" ")
}

/// Everything there is to ask about one path, in the order of the recording.
fn answers(path: &str, lists: &ViPilot) -> Vec<Value> {
    let route = pinned_route(path, lists).map(|route| match route {
        PinnedRoute::Render {
            variant,
            internal_path,
        } => json!({ "v": variant.as_str(), "p": internal_path }),
        PinnedRoute::Redirect { to, temporary } => json!({ "to": to, "t": temporary }),
    });
    let twins: Vec<FolderLang> = live_folders()
        .iter()
        .copied()
        .filter(|l| has_folder_twin(path, *l, lists))
        .collect();
    let twins = match twins.len() {
        21 => "*".to_owned(),
        _ => codes(&twins),
    };
    let alternates = alternate_set(path, |p| format!("https://x{p}"), lists).map(|set| {
        let entries: Vec<String> = set.iter().map(|(k, v)| format!("{k} {v}")).collect();
        entries.join(" ")
    });
    vec![
        json!(route),
        json!(pinned_pair(path, lists)),
        json!(pinned_variant(path, lists).map(RenderLang::as_str)),
        json!(has_vi_twin(path, lists)),
        json!(twins),
        json!(folder_prefixed(path, lists).map(|(l, plain)| (code(l), plain))),
        json!(alternates),
        json!(codes(&indexed_folder_twins(path, lists))),
        json!(strip_vi_prefix(path, lists)),
        json!(public_pathname(path, lists)),
    ]
}

#[test]
fn the_contract_is_read_and_is_what_typescript_has() {
    let contract = read_contract().unwrap();
    assert_eq!(contract.fixed.len(), 47);
    assert_eq!(contract.folder_families.len(), 3);
    let fixture = fixture();
    let (market, own) = (lists(&fixture.specs["market"]), &contract.lists);
    assert_eq!(own.live, market.live);
    assert_eq!(own.retired, market.retired);
    assert_eq!(own.families.len(), 12);
    assert_eq!(own.retired_families.len(), 0);
    assert_eq!(own.folders, market.folders);
    // Recorded with the first six; since then every folder is open, and new ones go to the end.
    assert!(own.indexed_folders.starts_with(&market.indexed_folders));
    assert_eq!(own.indexed_folders.len(), own.folders.len());
    assert_eq!(own.folder_missing.len(), 21);
    let raw: Value =
        serde_json::from_str(include_str!("../../../contract/languages.json")).unwrap();
    assert_eq!(raw["cookie"], LANG_COOKIE);
    for l in live_folders() {
        assert_eq!(raw["folders"][code(*l)], folder_of(*l));
    }
    for (slug, guide) in &contract.fixed {
        if let Some(pair) = &guide.pair {
            assert_eq!(contract.fixed[pair].pair.as_ref(), Some(slug));
        }
    }
}

/// With the contract's own lists: the export knew this translation as missing after it had come.
#[test]
fn the_german_used_car_checklist_has_its_page() {
    let (plain, german) = (
        "/tools/used-car-buying-checklist",
        "/de/tools/used-car-buying-checklist",
    );
    let de = FolderLang::of(Language::De).unwrap();
    assert!(has_folder_twin(plain, de, &VI_PILOT));
    assert_eq!(localized_href(plain, "de", &VI_PILOT), german);
    let render = PinnedRoute::Render {
        variant: RenderLang::Folder(de),
        internal_path: plain,
    };
    assert_eq!(pinned_route(german, &VI_PILOT), Some(render));
    let codes = [
        "en",
        "vi-VN",
        "ru",
        "ko",
        "fr",
        "zh-Hans",
        "zh-Hant",
        "ja",
        "km",
        "ms",
        "th",
        "hi",
        "tl",
        "id",
        "lo",
        "de",
        "pl",
        "ta",
        "es",
        "my",
        "tr",
        "ar",
        "he",
        "x-default",
    ];
    let set = alternate_set(plain, str::to_owned, &VI_PILOT).unwrap();
    assert!(set.iter().map(|(code, _)| *code).eq(codes));
}

#[test]
fn every_path_goes_where_typescript_sends_it() {
    let fixture = fixture();
    let lists = all_lists(&fixture);
    for row in &fixture.paths {
        let (name, path) = (row[0].as_str().unwrap(), row[1].as_str().unwrap());
        assert_eq!(answers(path, &lists[name]), row[2..], "{name} {path:?}");
    }
}

#[test]
fn links_stay_in_the_language_where_typescript_keeps_them() {
    const VARIANTS: [&str; 10] = [
        "en", "vi", "ko", "zh-hans", "zh-Hans", "tr", "fil", "xx", "", "KO",
    ];
    let fixture = fixture();
    let lists = all_lists(&fixture);
    for (name, href, expected) in &fixture.links {
        for (variant, expected) in VARIANTS.iter().zip(expected) {
            let got = localized_href(href, variant, &lists[name]);
            let expected = expected.as_ref().unwrap_or(href);
            assert_eq!(&got, expected, "{name} {href:?} {variant}");
        }
    }
}

#[test]
fn segments_and_tags_are_named_alike() {
    let fixture = fixture();
    let lists = all_lists(&fixture);
    for (name, s, folder, language, hreflang, indexed) in &fixture.segments {
        let lists = &lists[name];
        assert_eq!(live_folder_of(s, lists).map(code), folder.as_deref(), "{s}");
        assert_eq!(language_code(language_of_segment(s, lists)), language);
        assert_eq!(hreflang_of(s), hreflang);
        let own = language_of_code(s).and_then(FolderLang::of);
        assert_eq!(own.is_some_and(|l| folder_indexed(l, lists)), *indexed);
    }
    for (path, tag) in &fixture.tags {
        assert_eq!(&folder_path_tag(path), tag, "{path}");
    }
}

#[test]
fn a_browser_s_languages_are_ordered_as_in_typescript() {
    for (header, expected) in fixture().order {
        let got = accept_language_order(header.as_deref());
        assert_eq!(got, expected, "{header:?}");
    }
}

#[test]
fn a_cookie_decides_alone() {
    for (cookie, header, expected) in fixture().chosen {
        if cookie.as_deref().and_then(language_of_code).is_some() {
            let got = lang_variant_for(cookie.as_deref(), header.as_deref());
            assert_eq!(got.as_str(), expected, "{cookie:?} {header:?}");
        }
    }
    assert_eq!(lang_variant_for(None, None), LangVariant::En);
    assert_eq!(lang_variant_for(Some("xx"), Some("*")), LangVariant::En);
}

#[test]
fn a_request_gets_the_language_typescript_gives_it() {
    let fixture = fixture();
    for (tag, expected) in &fixture.tag_rows {
        let got = match_supported_language(tag).map(language_code);
        assert_eq!(got, expected.as_deref(), "{tag:?}");
    }
    for (cookie, header, expected) in &fixture.chosen {
        let got = lang_variant_for(cookie.as_deref(), header.as_deref());
        assert_eq!(got.as_str(), expected, "{cookie:?} {header:?}");
    }
}

/// A listing renders in every live language, and which of them a row has is asked of the row. No link and no hreflang is made from that.
#[test]
fn a_listing_is_served_in_every_folder() {
    let lists = &*VI_PILOT;
    assert_eq!(strip_vi_prefix("/ms/listings/abc", lists), "/listings/abc");
    assert_eq!(strip_vi_prefix("/vi/listings/abc", lists), "/listings/abc");
    let variant = pinned_variant("/ms/listings/abc", lists);
    assert_eq!(variant.map(RenderLang::as_str), Some("ms"));
    let pair = pinned_pair("/vi/listings/abc", lists);
    assert_eq!(pair.as_deref(), Some("/listings/abc"));
    assert_eq!(pinned_variant("/ms/listings/abc/edit", lists), None);
    assert_eq!(
        localized_href("/listings/abc", "ms", lists),
        "/listings/abc"
    );
    assert!(alternate_set("/listings/abc", str::to_owned, lists).is_none());
}
