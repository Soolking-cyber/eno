//! `src/lib/teachers/import-notice.ts`; unit `shared:lib/teachers#3`, note `shared-lib_teachers-3.md`.
//!
//! The words beside "Read my CV". The hash of [`notice_body`] goes into the consent record, so the texts come from
//! `rust/contract/teacher-import-notice.json` and are never retyped.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;

/// ⛔ The route refuses any other version with `409 notice_changed`.
pub const TEACHER_IMPORT_NOTICE_VERSION: &str = "2026-10-16b";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct NoticeText {
    pub en: &'static str,
    pub vi: &'static str,
}

#[derive(Deserialize)]
// The file is compiled in, so what it lends is for ever.
#[serde(bound(deserialize = "'de: 'static"))]
struct Notice {
    /// Only for the test: the constant above must be this.
    #[cfg(test)]
    version: String,
    parts: Vec<NoticeText>,
}

fn read_notice() -> serde_json::Result<Notice> {
    serde_json::from_str(include_str!("../../../contract/teacher-import-notice.json"))
}

/// The lead, the details and the label of the button, in the order of the page. The file is compiled in and a test reads it, so the empty
/// list is never served.
pub static IMPORT_NOTICE_PARTS: LazyLock<Vec<NoticeText>> = LazyLock::new(|| {
    read_notice().map_or_else(
        |error| {
            tracing::error!(%error, "teacher-import-notice.json");
            Vec::new()
        },
        |notice| notice.parts,
    )
});

/// The exact text of a notice, both languages, in the order shown: what the hash of the consent record covers.
#[must_use]
pub fn notice_body(parts: &[NoticeText]) -> String {
    let parts: Vec<String> = parts
        .iter()
        .map(|p| format!("{}\n{}", p.en, p.vi))
        .collect();
    parts.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The body was written by `oracle/notice.ts`.
    #[test]
    fn the_notice_is_the_one_of_the_typescript() {
        let notice = read_notice().unwrap();
        assert_eq!(notice.version, TEACHER_IMPORT_NOTICE_VERSION);
        assert_eq!(notice.parts, *IMPORT_NOTICE_PARTS);
        assert_eq!(
            notice_body(&IMPORT_NOTICE_PARTS),
            include_str!("../tests/fixtures/shared-lib_teachers-3-notice.txt")
        );
        assert_eq!(notice_body(&[]), "");
    }
}
