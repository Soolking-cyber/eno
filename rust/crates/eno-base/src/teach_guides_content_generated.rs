//! `src/lib/teach-guides/content.generated.ts`; unit `shared:lib/teach-guides#1`, note `shared-lib_teach-guides-1.md`.
//!
//! Only the key set of `TEACH_CONTENT`: the registry reads nothing else of it, and the pages that render a body stay in Next.
//! The slugs come with the registry in `rust/contract/teach-guides.json`.

use crate::teach_guides_registry::exported_content_slugs;

/// `Object.keys(TEACH_CONTENT)`, in that order.
pub fn teach_content_slugs() -> &'static [&'static str] {
    exported_content_slugs()
}

/// `Object.prototype.hasOwnProperty.call(TEACH_CONTENT, slug)`.
pub fn has_teach_content(slug: &str) -> bool {
    teach_content_slugs().contains(&slug)
}
