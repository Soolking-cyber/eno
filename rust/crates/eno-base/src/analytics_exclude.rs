//! `src/lib/analytics-exclude.ts`; unit `shared:lib#5`, note `shared-lib-5.md`.
//!
//! Only the host rule: the mark of a staff browser lives in that browser.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text;

const SITE_HOST: &str = "eno.vn";

/// The site itself or one of its subdomains. `host` as the `Host` header has it: with a port it is not the site.
#[must_use]
pub fn is_production_host(host: &str) -> bool {
    let host = text::to_lower_case(host);
    let host = host.strip_suffix('.').unwrap_or(&host);
    host.strip_suffix(SITE_HOST)
        .is_some_and(|before| before.is_empty() || before.ends_with('.'))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Recorded by `w/shared-lib-5/oracle/pure.ts`.
    #[test]
    fn as_the_typescript_knows_the_site() {
        let cases: Vec<(String, bool)> =
            serde_json::from_str(include_str!("../tests/fixtures/shared-lib-5-hosts.json"))
                .unwrap();
        assert!(cases.len() > 30);
        for (host, want) in cases {
            assert_eq!(is_production_host(&host), want, "{host:?}");
        }
    }
}
