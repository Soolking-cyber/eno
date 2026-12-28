//! `src/lib/vi-restore-data.ts` and the tables of `src/lib/vi-restore.ts`; unit `area:messages#2`, note `area-messages-2.md`.
//!
//! From `contract/vi-restore.json`, exported from the TypeScript. Keys are one or two plain a-z words, values the same words with
//! their marks.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

pub(crate) type Table = HashMap<Box<str>, Box<str>>;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tables {
    /// Fixed two-word chat phrases.
    pub phrases: Table,
    /// The everyday chat vocabulary, where listing text would pick a different word.
    pub words: Table,
    /// A last word that is a sentence-final particle.
    pub tail: Table,
    /// A syllable and its most frequent written form in eno's own text.
    pub uni: Table,
    /// A pair whose usual form differs from picking each word alone.
    pub big: Table,
}

fn read_tables() -> serde_json::Result<Tables> {
    serde_json::from_str(include_str!("../../../contract/vi-restore.json"))
}

/// The file is compiled in and a test reads it, so the empty tables are never used.
pub(crate) static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    read_tables().unwrap_or_else(|error| {
        tracing::error!(%error, "vi-restore.json");
        Tables::default()
    })
});

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn every_table_is_read_and_has_the_shape_the_reader_relies_on() {
        let t = read_tables().unwrap();
        for (table, entries, words) in [
            (&t.phrases, 160, 2),
            (&t.words, 92, 1),
            (&t.tail, 4, 1),
            (&t.uni, 885, 1),
            (&t.big, 1034, 2),
        ] {
            assert_eq!(table.len(), entries);
            for (key, form) in table {
                assert_eq!(key.split(' ').count(), words, "{key}");
                assert_eq!(form.split(' ').count(), words, "{key}");
                assert!(
                    key.split(' ')
                        .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase())),
                    "{key}"
                );
                for word in form.split(' ') {
                    let first = word.chars().next().unwrap();
                    assert_eq!(first.to_uppercase().count(), 1, "{key}");
                    assert_eq!(first.len_utf16(), 1, "{key}");
                }
            }
        }
    }
}
