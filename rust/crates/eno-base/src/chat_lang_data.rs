//! `src/lib/chat-lang-data.ts` and the word lists of `src/lib/chat-lang.ts`; unit `area:messages#1`, note `area-messages-1.md`.
//!
//! From `contract/chat-lang.json`, exported from the TypeScript. All words are lower case and without marks.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use serde::Deserialize;

type Words = HashSet<Box<str>>;
type Weights = HashMap<Box<str>, f64>;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Tables {
    /// What may follow the first consonants of a Vietnamese syllable.
    pub rhymes: Words,
    /// Greetings and laughs both sides know.
    pub neutral: Words,
    /// Loanwords as usual in Vietnamese chat as in English: they say nothing.
    pub loan: Words,
    /// Vietnamese chat shorthand that is no syllable.
    pub vi_teen: Weights,
    /// Pairs of words, each of them ambiguous, that settle the language.
    pub vi_bigrams: Words,
    pub en_bigrams: Words,
    /// Words shaped like a Vietnamese syllable: above 0 they are Vietnamese more often, below 0 English.
    pub vi_weight: Weights,
    pub en_words: Words,
}

fn read_tables() -> serde_json::Result<Tables> {
    serde_json::from_str(include_str!("../../../contract/chat-lang.json"))
}

/// The file is compiled in and a test reads it, so the empty tables are never used.
pub(crate) static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    read_tables().unwrap_or_else(|error| {
        tracing::error!(%error, "chat-lang.json");
        Tables::default()
    })
});

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn every_table_is_read() {
        let t = read_tables().unwrap();
        for (table, entries) in [
            (&t.rhymes, 107),
            (&t.neutral, 14),
            (&t.loan, 56),
            (&t.vi_bigrams, 79),
            (&t.en_bigrams, 32),
            (&t.en_words, 1046),
        ] {
            assert_eq!(table.len(), entries);
        }
        assert_eq!((t.vi_teen.len(), t.vi_weight.len()), (25, 528));
        // Every score is a multiple of 1/8, so that sums of them are exact.
        let weights = t.vi_teen.values().chain(t.vi_weight.values());
        assert!(
            weights
                .map(|weight| weight * 2.0)
                .all(|twice| twice.fract() == 0.0)
        );
    }
}
