//! `src/lib/concierge/converse-words.ts`: "stop", "doesn't matter", "yes" and "no" in the other languages the mascot speaks.
//! Whole answers only. The words are `meant` of `rust/contract/concierge-understand.json`.
#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashMap, sync::LazyLock};

use js_compat::text::{nfc, to_lower_case};
use serde::Deserialize;

use crate::jsre::Re;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meant {
    End,
    Any,
    Yes,
    No,
}

#[derive(Deserialize)]
struct File {
    meant: HashMap<String, String>,
}

/// Spaces and marks are the speech reader's, not the person's.
fn bare(s: &str) -> String {
    static QUOTES: LazyLock<Re> = LazyLock::new(|| Re::new("[’‘]"));
    static MARKS: LazyLock<Re> = LazyLock::new(|| Re::new(r"[\s\p{P}\p{S}]+"));
    MARKS.blank(&QUOTES.blank(&to_lower_case(&nfc(s)), "'"), "")
}

static MEANT: LazyLock<HashMap<String, Meant>> = LazyLock::new(|| {
    let file: File =
        serde_json::from_str(include_str!("../../../contract/concierge-understand.json"))
            .inspect_err(|error| tracing::error!(%error, "concierge-understand.json"))
            .unwrap_or(File {
                meant: HashMap::new(),
            });
    // In this order: a word that stands in two lists means what the later one says.
    [
        ("no", Meant::No),
        ("yes", Meant::Yes),
        ("any", Meant::Any),
        ("end", Meant::End),
    ]
    .into_iter()
    .flat_map(|(key, meant)| {
        let words = file.meant.get(key).map_or("", String::as_str);
        words
            .split('|')
            .map(move |w| (bare(w), meant))
            .collect::<Vec<_>>()
    })
    .collect()
});

#[must_use]
pub fn meant_elsewhere(sentence: &str) -> Option<Meant> {
    MEANT.get(&bare(sentence)).copied()
}

/// Written in letters the shelves and places here are not.
#[must_use]
pub fn other_script(s: &str) -> bool {
    static OTHER: LazyLock<Re> =
        LazyLock::new(|| Re::new(r"[^\p{Script=Latin}\p{Script=Common}\p{Script=Inherited}]"));
    OTHER.test(s)
}
