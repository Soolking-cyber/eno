//! `src/lib/affiliate-qr.ts`; unit `shared:lib#3`, note `shared-lib-3.md`.
//!
//! `affiliateQrSvg` stays in TypeScript: only a page calls it. The picture itself is [`crate::qr_svg::qr_svg`].
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::trim;
use url::Url;

/// The address in the form a browser gives it, when it is `https`.
#[must_use]
pub fn safe_affiliate_url(url: Option<&str>) -> Option<String> {
    let url = Url::parse(trim(url?)).ok()?;
    (url.scheme() == "https").then(|| url.into())
}
