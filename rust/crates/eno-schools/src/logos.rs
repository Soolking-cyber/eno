//! `src/lib/schools/logos.ts`; unit `shared:lib/schools#1`, note `shared-lib_schools-1.md`.

// Done: the skeleton's exceptions end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashMap, sync::LazyLock};

/// `SCHOOL_LOGO_STAMPS`, exported from `src/generated/school-logos.ts`: slug to content stamp.
static STAMPS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    // A broken file means monograms; the test reads every entry.
    serde_json::from_str(include_str!("../../../contract/school-logos.json")).unwrap_or_default()
});

/// The content stamp of a school's logo tile, or `None` when the page draws the monogram.
#[must_use]
pub fn school_logo(slug: &str) -> Option<String> {
    STAMPS.get(slug).cloned()
}
