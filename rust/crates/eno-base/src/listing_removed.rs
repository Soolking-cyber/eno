//! `src/lib/listing-removed.ts`; unit `shared:lib#28`, note `shared-lib-28.md`.
#![warn(unused, clippy::all, clippy::todo)]

use crate::listing_where::{Column, ListingWhere, Scalar, Test};

/// The status of a listing that is gone for good and kept as a gravestone.
pub const LISTING_REMOVED: &str = "removed";

/// `NOT_REMOVED`, for a filter. In SQL: `status <> 'removed'`.
#[must_use]
pub fn not_removed() -> ListingWhere {
    let removed = Scalar::Text(LISTING_REMOVED.to_owned());
    ListingWhere::Is(Column::Status, Test::Differs(removed))
}

#[must_use]
pub fn is_removed_status(s: Option<&str>) -> bool {
    s == Some(LISTING_REMOVED)
}
