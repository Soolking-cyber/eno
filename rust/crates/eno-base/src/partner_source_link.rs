//! `src/lib/partner-source-link.ts`; unit `shared:lib#37`, note `shared-lib-37.md`.
//!
//! The websites of the partner shops, `contract/partner-shops.json` exported from the TypeScript. ⛔ A stored link to a listing's original
//! page is answered only if it is on its own partner's site, and only to staff and the shop's own login.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerSource {
    pub handle: String,
    /// Exact; each also with `www.` before it.
    pub hosts: Vec<String>,
    /// Where a listing without a page of its own leads.
    pub home: String,
    /// Only for a site that has no https at all.
    #[serde(default)]
    pub allow_http: bool,
}

impl PartnerSource {
    fn is_at(&self, host: &str) -> bool {
        self.hosts
            .iter()
            .any(|own| host == own || host.strip_prefix("www.") == Some(own.as_str()))
    }
}

fn read_sources() -> serde_json::Result<Vec<PartnerSource>> {
    #[derive(Deserialize)]
    struct Shops {
        sources: Vec<PartnerSource>,
    }
    serde_json::from_str::<Shops>(include_str!("../../../contract/partner-shops.json"))
        .map(|shops| shops.sources)
}

/// `PARTNER_SOURCES`, in its order. The file is compiled in and a test reads it, so the empty list, which refuses every link, is never used.
pub static PARTNER_SOURCES: LazyLock<Vec<PartnerSource>> = LazyLock::new(|| {
    read_sources().unwrap_or_else(|error| {
        tracing::error!(%error, "partner-shops.json: sources");
        Vec::new()
    })
});

/// Whether `url` may be served as the original page of a listing of the shop `handle`.
#[must_use]
pub fn partner_source_url_ok(handle: Option<&str>, url: Option<&str>) -> bool {
    let (Some(handle), Some(url)) = (handle, url) else {
        return false;
    };
    let Some(source) = PARTNER_SOURCES.iter().find(|s| s.handle == handle) else {
        return false;
    };
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    let scheme = url.scheme() == "https" || (source.allow_http && url.scheme() == "http");
    let login = !url.username().is_empty() || url.password().is_some_and(|word| !word.is_empty());
    scheme
        && !login
        && url.port().is_none()
        && url.host_str().is_some_and(|host| source.is_at(host))
}

/// Whether `url` is on any partner's own site: a guide's link there is a paid one and is marked so.
#[must_use]
pub fn is_partner_site_url(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url
                .host_str()
                .is_some_and(|host| PARTNER_SOURCES.iter().any(|source| source.is_at(host)))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn lines() -> impl Iterator<Item = Value> {
        include_str!("../tests/fixtures/shared-lib-37-sources.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
    }

    /// Recorded by `oracle/pure.ts`. First the list, then a handle, an address, and what each function said.
    #[test]
    fn answers_as_the_typescript() {
        let list = read_sources().unwrap();
        let list = list
            .iter()
            .map(|s| json!([s.handle, s.hosts, s.home, s.allow_http]));
        assert_eq!(json!(list.collect::<Vec<_>>()), lines().next().unwrap());
        let (mut run, mut yes) = (0, 0);
        for case in lines().skip(1) {
            let url = case[1].as_str();
            let ok = partner_source_url_ok(case[0].as_str(), url);
            assert_eq!(json!(ok), case[2], "{case}");
            if let Some(url) = url {
                assert_eq!(json!(is_partner_site_url(url)), case[3], "{case}");
            }
            run += 1;
            yes += usize::from(ok);
        }
        assert!(run > 400 && yes > 60, "{run} {yes}");
    }

    #[test]
    fn every_home_page_is_on_its_own_site() {
        for source in PARTNER_SOURCES.iter() {
            assert!(partner_source_url_ok(
                Some(&source.handle),
                Some(&source.home)
            ));
        }
    }
}
