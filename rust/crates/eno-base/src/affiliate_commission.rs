//! `src/lib/affiliate-commission.ts`; unit `shared:lib#3`, note `shared-lib-3.md`.
#![warn(unused, clippy::all, clippy::todo)]

use url::Url;

const COMMISSION_HOSTS: [&str; 3] = ["go.isclix.com", "shorten.asia", "click.accesstrade.vn"];

/// `commissionUrlPrefixes`: how such an address starts when it is stored, for a `startsWith` in a query.
pub const COMMISSION_URL_PREFIXES: [&str; 6] = [
    "https://go.isclix.com/",
    "https://www.go.isclix.com/",
    "https://shorten.asia/",
    "https://www.shorten.asia/",
    "https://click.accesstrade.vn/",
    "https://www.click.accesstrade.vn/",
];

/// The address pays a commission: its host is one of the networks.
#[must_use]
pub fn is_commission_link(url: Option<&str>) -> bool {
    let Some(url) = url.and_then(|url| Url::parse(url).ok()) else {
        return false;
    };
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    COMMISSION_HOSTS.contains(&host.strip_prefix("www.").unwrap_or(&host))
}

#[cfg(test)]
#[path = "shared_lib_3_tests.rs"]
pub(crate) mod tests;
