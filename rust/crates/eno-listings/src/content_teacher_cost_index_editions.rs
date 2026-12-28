//! `src/content/teacher-cost-index/editions.ts`; unit `shared:content/teacher-cost-index#1`, note `shared-content_teacher-cost-index-1.md`.
//!
//! Others also import `EDITION_FILES` and `ERRATA_FILE`.
//!
//! The raw text of the frozen files, compiled in; `teacher_cost_index_editions` parses it. `rust/contract/teacher-cost-index-*.json` are
//! byte copies of `src/content/teacher-cost-index/`, which stays the source (the freeze script writes there). A new month is one more copy and
//! one more line here: the test below fails until both are done.

/// `(edition id, JSON text)` of every frozen edition, newest first.
pub const EDITION_FILES: &[(&str, &str)] = &[
    (
        "2026-12",
        include_str!("../../../contract/teacher-cost-index-2026-12.json"),
    ),
    (
        "2026-10",
        include_str!("../../../contract/teacher-cost-index-2026-10.json"),
    ),
];

/// `errata.json`, which TypeScript imports beside the list.
pub const ERRATA_FILE: &str = include_str!("../../../contract/teacher-cost-index-errata.json");

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::{error::Error, fs, path::Path};

    /// What TypeScript imports, written by `w/shared-content_teacher-cost-index-1/oracle/x.ts`.
    const TYPESCRIPT: &str =
        include_str!("../tests/fixtures/shared-content_teacher-cost-index-1.json");

    fn compact(text: &str) -> Result<String, serde_json::Error> {
        serde_json::to_string(&serde_json::from_str::<Value>(text)?)
    }

    /// Values and key order. A frozen edition never changes, so the fixture stays true when newer months are added in front of it.
    #[test]
    fn editions_are_what_typescript_imports() -> Result<(), Box<dyn Error>> {
        let fixture: Value = serde_json::from_str(TYPESCRIPT)?;
        let expected: Vec<(String, String)> = serde_json::from_value(fixture["editions"].clone())?;
        assert_eq!(expected.len(), 2);
        let older = &EDITION_FILES[EDITION_FILES.len() - expected.len()..];
        for ((id, text), (want_id, want)) in older.iter().zip(&expected) {
            assert_eq!(id, want_id);
            assert_eq!(&compact(text)?, want, "{id}");
        }
        // Errata are append-only, and there were none when the fixture was written.
        assert_eq!(fixture["errata"], "[]");
        assert!(serde_json::from_str::<Value>(ERRATA_FILE)?.is_array());
        Ok(())
    }

    #[test]
    fn ids_are_the_files_own_and_newest_first() -> Result<(), Box<dyn Error>> {
        for (id, text) in EDITION_FILES {
            assert_eq!(serde_json::from_str::<Value>(text)?["edition"], *id);
        }
        assert!(EDITION_FILES.windows(2).all(|w| w[0].0 > w[1].0));
        Ok(())
    }

    fn is_edition_id(name: &str) -> bool {
        name.len() == 7
            && name.bytes().enumerate().all(|(i, b)| {
                if i == 4 {
                    b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            })
    }

    /// The copies against the directory the freeze script writes. Without the TypeScript app beside `rust/` there is nothing to compare.
    #[test]
    fn copies_match_the_content_directory() -> Result<(), Box<dyn Error>> {
        let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src");
        if !app.is_dir() {
            return Ok(());
        }
        let dir = app.join("content/teacher-cost-index");
        let mut ids = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let name = entry?.file_name();
            if let Some(id) = name
                .to_str()
                .and_then(|n| n.strip_suffix(".json"))
                .filter(|id| is_edition_id(id))
            {
                ids.push(id.to_owned());
            }
        }
        ids.sort_unstable_by(|a, b| b.cmp(a));
        assert_eq!(
            ids,
            EDITION_FILES.iter().map(|(id, _)| *id).collect::<Vec<_>>()
        );
        for (id, text) in EDITION_FILES {
            assert_eq!(
                fs::read_to_string(dir.join(format!("{id}.json")))?,
                *text,
                "{id}"
            );
        }
        assert_eq!(fs::read_to_string(dir.join("errata.json"))?, ERRATA_FILE);
        Ok(())
    }
}
