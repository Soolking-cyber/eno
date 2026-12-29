//! `src/lib/ads/reasons.ts`; unit `shared:lib/ads#4`, note `shared-lib_ads-4.md`.
//!
//! What `"ListingAd"."failReason"` says when nothing was charged, or nothing is shown. Stored: never reworded.
#![warn(unused, clippy::all, clippy::todo)]

/// Paid after eno removed the ad: it is never shown, and the row waits for a refund by hand.
pub const CREATIVE_REMOVED_PAID: &str = "creative_removed_after_payment";

pub const UNPAID_CANCELLED: &str = "authorization_cancelled";

pub const UNPAID_EXPIRED: &str = "authorization_expired_unpaid";
