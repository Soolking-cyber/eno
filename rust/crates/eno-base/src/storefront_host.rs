//! `src/lib/storefront-host.ts`; unit `shared:lib#55`, note `shared-lib-55.md`.
//!
//! Which host is a shop's: `<label>.eno.vn`, the label being the shop's handle without its underscores. Shape only; whether the shop
//! exists is `eno_listings::storefront`'s question. The `Host` header is the visitor's: what is not surely a shop's host is `None`,
//! and `None` means the ordinary site. `eno_guard` answers the same for the hosts it routes.

#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashSet, sync::LazyLock};

use js_compat::text::{to_lower_case, trim};
use serde::Deserialize;
use url::{ParseError, Position, Url};

use crate::handle_format::{is_handle_shape, is_reserved_handle};

#[derive(Deserialize)]
struct Guard {
    hosts: Hosts,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hosts {
    infrastructure_labels: HashSet<String>,
}

/// `INFRA_SUBDOMAINS`, exported. A test fails if the file does not say it.
static INFRA: LazyLock<HashSet<String>> = LazyLock::new(|| {
    serde_json::from_str::<Guard>(include_str!("../../../contract/guard.json"))
        .map(|guard| guard.hosts.infrastructure_labels)
        .unwrap_or_default()
});

/// `new URL(…).host`
fn host_of(url: &Url) -> &str {
    if url.has_host() {
        &url[Position::BeforeHost..Position::AfterPort]
    } else {
        ""
    }
}

/// The host the shops' hosts hang off: the app's own without `www.`. Empty when there is none.
#[must_use]
pub fn storefront_base_host(app_url: Option<&str>) -> String {
    app_url
        .and_then(|url| Url::parse(url).ok())
        .map_or_else(String::new, |url| base_of(&url).to_owned())
}

fn base_of(url: &Url) -> &str {
    let host = host_of(url);
    host.strip_prefix("www.").unwrap_or(host)
}

/// A host of ours that is no shop's, whatever the handle rules say.
#[must_use]
pub fn is_infra_subdomain(label: &str) -> bool {
    INFRA.contains(label)
}

/// RFC 1123: letters, digits and hyphens, none at the ends, at most 63.
#[must_use]
pub fn is_hostname_label(label: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    label.len() <= 63
        && label.bytes().all(|b| plain(b) || b == b'-')
        && label.bytes().next().is_some_and(plain)
        && label.bytes().next_back().is_some_and(plain)
}

/// Both ways, host to label and handle to label, ask this one, so that no link names a host that is then not served.
fn is_storefront_label(label: &str) -> bool {
    !is_infra_subdomain(label)
        && is_handle_shape(label)
        && !is_reserved_handle(label)
        && is_hostname_label(label)
}

/// The label a handle's shop would have, `None` when it can have none and keeps `eno.vn/<handle>`. Two handles can share a label.
#[must_use]
pub fn storefront_subdomain_label(handle: &str) -> Option<String> {
    let handle = to_lower_case(handle);
    if !is_handle_shape(&handle) || is_reserved_handle(&handle) {
        return None;
    }
    Some(subdomain_key(&handle)).filter(|label| is_storefront_label(label))
}

/// The handle without underscores: what two handles must not share.
#[must_use]
pub fn subdomain_key(handle: &str) -> String {
    to_lower_case(handle).replace('_', "")
}

/// The name in front of `.<base>`, which may be empty or have dots.
fn in_front<'a>(host: &'a str, base: &str) -> Option<&'a str> {
    host.strip_suffix(base)?.strip_suffix('.')
}

/// Exactly one label: the certificate covers no more.
fn is_one_label(name: &str) -> bool {
    !name.is_empty() && !name.contains('.')
}

/// What a host with an underscore is. `None`: it has none. `Some(None)`: nothing answers there. `Some(Some(label))`: the shop's host it
/// should have been.
#[must_use]
pub fn underscore_host(host: Option<&str>, app_host: &str) -> Option<Option<String>> {
    let host = to_lower_case(without_port(host?));
    if !host.contains('_') {
        return None;
    }
    let base = to_lower_case(without_port(app_host));
    if base.is_empty() {
        return Some(None);
    }
    let label = in_front(&host, &base).filter(|name| is_one_label(name));
    Some(
        label
            .map(subdomain_key)
            .filter(|label| is_storefront_label(label)),
    )
}

/// The label of a shop's host, `None` for the ordinary site. A label is not yet a handle: `sdcstore` is the host of `sdc_store`.
#[must_use]
pub fn storefront_handle_from_host(host: Option<&str>, app_host: &str) -> Option<String> {
    let host = to_lower_case(without_port(host?));
    let base = to_lower_case(without_port(app_host));
    if base.is_empty() {
        return None;
    }
    in_front(&host, &base)
        .filter(|name| is_one_label(name) && is_storefront_label(name))
        .map(str::to_owned)
}

/// A host under ours that is no site of its own (`cdn.eno.vn`, `help.eno.vn`, `a.b.eno.vn`), which must not show a copy of the site.
/// Ask after the names that are something.
#[must_use]
pub fn stray_host(host: Option<&str>, app_host: &str) -> bool {
    let Some(host) = host else {
        return false;
    };
    let host = to_lower_case(without_port(host));
    let host = host.strip_suffix('.').unwrap_or(&host);
    let base = to_lower_case(without_port(app_host));
    !base.is_empty()
        && in_front(host, &base).is_some_and(|name| name != "www")
        && storefront_handle_from_host(Some(host), app_host).is_none()
        && underscore_host(Some(host), app_host).is_none()
}

/// An IPv6 address keeps its brackets and so never matches.
fn without_port(host: &str) -> &str {
    let host = trim(host);
    if host.starts_with('[') {
        host.find(']').map_or(host, |close| &host[..=close])
    } else {
        host.rfind(':').map_or(host, |colon| &host[..colon])
    }
}

/// The address of a shop by the shape of its handle. Whether that host serves this very shop is
/// `eno_listings::storefront::storefront_canonical`.
pub fn storefront_url(handle: &str, app_origin: &str) -> Result<String, ParseError> {
    match storefront_subdomain_label(handle) {
        Some(label) => storefront_label_url(&label, app_origin),
        None => {
            let origin = Url::parse(app_origin)?.origin().ascii_serialization();
            Ok(format!("{origin}/{}", to_lower_case(handle)))
        }
    }
}

/// `https://<label>.<base>`: the one place where a shop's host is written.
pub fn storefront_label_url(label: &str, app_origin: &str) -> Result<String, ParseError> {
    let app = Url::parse(app_origin)?;
    Ok(format!("{}://{label}.{}", app.scheme(), base_of(&app)))
}

/// Where a visitor of a shop's host signs in: on the site itself, because a shop's host has no session. `None`: where they are.
#[must_use]
pub fn apex_sign_in_url_for(host: Option<&str>, app_url: Option<&str>) -> Option<String> {
    let app = Url::parse(app_url?).ok()?;
    storefront_handle_from_host(host, host_of(&app))?;
    Some(format!("{}/signin", app.origin().ascii_serialization()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn the_hosts_of_the_service_are_in_the_contract() {
        assert!(INFRA.len() > 40);
        assert!(["www", "sb", "teacher", "ucp", "_domainkey"].map(is_infra_subdomain) == [true; 5]);
        assert!(!is_infra_subdomain("sdcstore"));
    }

    /// `oracle/pure.ts` of the unit. `SHARED_LIB_55_FULL`: the folder of the whole recording, unpacked.
    #[test]
    fn answers_as_the_typescript() {
        let recorded = match std::env::var("SHARED_LIB_55_FULL") {
            Ok(full) => std::fs::read_to_string(full + "/shared-lib-55-host.jsonl").unwrap(),
            Err(_) => include_str!("../tests/fixtures/shared-lib-55-host.jsonl").to_owned(),
        };
        let or_throws = |url: Result<String, ParseError>| {
            url.map_or_else(|_| json!({ "throws": true }), Value::from)
        };
        let mut wrong = Vec::new();
        for line in recorded.lines() {
            let (name, a, expected): (String, Vec<Value>, Value) =
                serde_json::from_str(line).unwrap();
            let (first, second) = (a[0].as_str(), a.get(1).and_then(Value::as_str));
            let text = || first.unwrap();
            let base = || second.unwrap();
            let got = match &*name {
                "baseHost" => json!(storefront_base_host(first)),
                "infra" => json!(is_infra_subdomain(text())),
                "hostname" => json!(is_hostname_label(text())),
                "key" => json!(subdomain_key(text())),
                "label" => json!(storefront_subdomain_label(text())),
                "underscore" => {
                    json!(underscore_host(first, base()).map(|label| json!({ "label": label })))
                }
                "fromHost" => json!(storefront_handle_from_host(first, base())),
                "stray" => json!(stray_host(first, base())),
                "url" => or_throws(storefront_url(text(), base())),
                "labelUrl" => or_throws(storefront_label_url(text(), base())),
                "apex" => json!(apex_sign_in_url_for(first, second)),
                _ => unreachable!("{name}"),
            };
            if got != expected {
                wrong.push(format!("{line} but {got}"));
            }
        }
        assert!(recorded.lines().count() > 1000);
        assert!(
            wrong.is_empty(),
            "{}: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(20)]
        );
    }
}
