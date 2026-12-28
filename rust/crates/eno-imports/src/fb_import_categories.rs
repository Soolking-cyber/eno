//! `src/lib/fb-import/categories.ts`; unit `shared:lib/fb-import#1`, note `shared-lib_fb-import-1.md`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::taxonomy::{TAXONOMY, is_postable_category};

static SLUGS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    TAXONOMY
        .iter()
        .map(|c| c.slug.as_str())
        .filter(|slug| is_postable_category(Some(slug)) && *slug != "jobs")
        .collect()
});

/// What Import offers: every shelf a person can post to except Jobs.
#[must_use]
pub fn import_categories() -> &'static [&'static str] {
    &SLUGS
}
