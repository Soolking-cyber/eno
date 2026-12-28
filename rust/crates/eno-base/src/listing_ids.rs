//! `src/lib/listing-ids.ts`; unit `shared:lib#26`, note `shared-lib-26.md`. `chunkListingIds` is the page's and stays there.
#![warn(unused, clippy::all, clippy::todo)]

/// ⛔ One answer to `GET /api/listings?ids=` covers at most this many, and says which: a device forgets the saved listings it asked for and
/// did not get.
pub const IDS_FAST_PATH_MAX: i64 = 200;

/// A saved listing in one of these is kept: live, or ended in its own way. Any other counts as gone.
pub const SAVED_KEEPABLE_STATUSES: [&str; 4] = ["active", "sold", "expired", "stale"];

/// The most ids one write to `/api/saved-listings` may name.
pub const SAVED_IDS_PER_WRITE: usize = 200;

/// `SAVED_LISTING_ID_RE`: what a listing id may look like there.
#[must_use]
pub fn is_saved_listing_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
