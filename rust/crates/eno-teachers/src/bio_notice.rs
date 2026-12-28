//! `src/lib/teachers/bio-notice.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.
//!
//! The words beside "Improve with AI". The hash of [`bio_notice_body`] goes into the consent record, so the texts come from
//! `rust/contract/teacher-bio-notice.json` and are never retyped.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;

use crate::import_notice::{NoticeText, notice_body};

/// ⛔ The route refuses any other version with `409 notice_changed`.
pub const TEACHER_BIO_NOTICE_VERSION: &str = "2026-10-22";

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
    serde_json::from_str(include_str!("../../../contract/teacher-bio-notice.json"))
}

/// The exact text of the notice, both languages: the label of the button, then the sentences in the order of the page. The file is compiled
/// in and a test reads it, so the empty text is never served.
#[must_use]
pub fn bio_notice_body() -> &'static str {
    static BODY: LazyLock<String> = LazyLock::new(|| {
        read_notice().map_or_else(
            |error| {
                tracing::error!(%error, "teacher-bio-notice.json");
                String::new()
            },
            |notice| notice_body(&notice.parts),
        )
    });
    &BODY
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use js_compat::text::utf16_len;
    use sha2::{Digest, Sha256};

    use super::*;

    /// The body was hashed by `oracle/pure.ts`.
    #[test]
    fn the_notice_is_the_one_of_the_typescript() {
        let notice = read_notice().unwrap();
        assert_eq!(notice.version, TEACHER_BIO_NOTICE_VERSION);
        assert_eq!(notice.parts.len(), 8);
        let body = bio_notice_body();
        assert_eq!((utf16_len(body), body.len()), (1818, 2158));
        let hash = Sha256::digest(body);
        let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(
            hash,
            "3caf56c21b121227532e0497a56b9a9b8fb686e3cee1034b6ecdcc14b79f70dc"
        );
    }
}
