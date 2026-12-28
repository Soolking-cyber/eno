//! `src/lib/thin-import.ts`; unit `shared:lib#59`, note `shared-lib-59.md`.
//!
//! One rule for the sitemap and the listing page's robots tag: an import is a row with an `externalId` that is not `fb:`, and a thin
//! one has a description under [`MIN_IMPORT_DESCRIPTION_CHARS`] characters. A member's post is never judged by its length.

pub const MIN_IMPORT_DESCRIPTION_CHARS: usize = 200;

/// An empty string is an import too, as the sitemap's SQL reads it.
#[must_use]
pub fn is_import(external_id: Option<&str>) -> bool {
    external_id.is_some_and(|id| !id.starts_with("fb:"))
}

/// Characters as Postgres counts them (code points), so that the page and the sitemap's `length()` agree.
#[must_use]
pub fn is_thin_import(external_id: Option<&str>, description: Option<&str>) -> bool {
    is_import(external_id)
        && description.unwrap_or("").chars().count() < MIN_IMPORT_DESCRIPTION_CHARS
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// `[externalId, description piece, times, isImport, isThinImport]`, written by the TypeScript.
    #[test]
    fn as_typescript() {
        let lines = include_str!("../tests/fixtures/shared-lib-59_thin.jsonl").lines();
        let mut compared = 0;
        for line in lines {
            let (id, piece, times, import, thin): (
                Option<String>,
                Option<String>,
                usize,
                bool,
                bool,
            ) = serde_json::from_str(line).unwrap();
            let description = piece.map(|piece| piece.repeat(times));
            assert_eq!(is_import(id.as_deref()), import, "{line}");
            assert_eq!(
                is_thin_import(id.as_deref(), description.as_deref()),
                thin,
                "{line}"
            );
            compared += 1;
        }
        assert!(compared > 100);
    }
}
