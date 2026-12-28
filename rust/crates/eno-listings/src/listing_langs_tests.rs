#![allow(clippy::unwrap_used)]

use eno_base::lang_pinned::VI_PILOT;
use serde::Deserialize;

use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    title_vi: Option<String>,
    description: Option<String>,
    description_vi: Option<String>,
    saved: Vec<String>,
    /// Only the first five folders are open to Google.
    few: bool,
    twin: bool,
    set: Option<Vec<(String, String)>>,
}

fn lang(code: &str) -> SavedLang {
    let folder = |l| FolderLang::of(l).map(SavedLang::Folder);
    Language::from_code(code)
        .and_then(folder)
        .unwrap_or(SavedLang::En)
}

/// What `listingAlternates` and `hasListingViTwin` answered.
#[test]
fn the_addresses_are_those_of_typescript() {
    let mut few = VI_PILOT.clone();
    few.indexed_folders = few.folders.iter().copied().take(5).collect();
    let (mut twins, mut alone) = (0, 0);
    for line in include_str!("../tests/fixtures/listing-langs.jsonl").lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let saved: Vec<SavedLang> = case.saved.iter().map(|code| lang(code)).collect();
        let row = ListingWords {
            id: case.id,
            title: String::new(),
            title_vi: case.title_vi,
            description: case.description,
            description_vi: case.description_vi,
            created_at: DbTime::now(),
            seller_id: String::new(),
        };
        assert_eq!(has_listing_vi_twin(&row, &saved), case.twin, "{line}");
        let lists = if case.few { &few } else { &*VI_PILOT };
        let set = listing_alternates(&row, &saved, "https://eno.vn", lists);
        let set = set.map(|set| {
            let own = |(lang, at): (&str, String)| (lang.to_owned(), at);
            set.into_iter().map(own).collect::<Vec<_>>()
        });
        assert_eq!(set, case.set, "{line}");
        twins += u32::from(case.twin);
        alone += u32::from(case.set.is_none());
    }
    assert!(twins > 20 && alone > 20, "{twins} {alone}");
}
