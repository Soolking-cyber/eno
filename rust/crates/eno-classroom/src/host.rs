//! `src/lib/classroom/host.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.
//!
//! `classroom.<base>` is the address of eno Classroom, not a second site: it sends every page to `/classroom` on the app's own origin,
//! where the session is. The redirect itself is still made by `src/proxy.ts`; here only [`classroom_address`] is called.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::storefront_host::storefront_base_host;
use js_compat::text::to_lower_case;
use url::Url;

use crate::constants::{CLASSROOM_PATH, CLASSROOM_SUBDOMAIN};

/// The classroom's host for this app, or nothing where its address says none.
#[must_use]
pub fn classroom_host(app_url: Option<&str>) -> String {
    let base = storefront_base_host(app_url);
    if base.is_empty() {
        return base;
    }
    format!("{CLASSROOM_SUBDOMAIN}.{base}")
}

/// Is this `Host` header the classroom's? Case, a port and one dot at the end do not matter. An app address with a port never matches.
#[must_use]
pub fn is_classroom_host(host: Option<&str>, app_url: Option<&str>) -> bool {
    let want = classroom_host(app_url);
    let Some(host) = host.filter(|host| !host.is_empty() && !want.is_empty()) else {
        return false;
    };
    let host = to_lower_case(host);
    let bare = match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => &host,
    };
    bare.strip_suffix('.').unwrap_or(bare) == want
}

/// Is this path, without a language in front, a page of the classroom?
#[must_use]
pub fn is_classroom_path(p: &str) -> bool {
    p.strip_prefix(CLASSROOM_PATH)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// `.` or `..`, written plainly or as `%2e`.
fn is_dot_segment(segment: &str) -> bool {
    segment.len() <= 6 && matches!(&*to_lower_case(segment).replace("%2e", "."), "." | "..")
}

/// The path and query on the app for a path on the classroom's host. ⛔ What could leave `/classroom` once it is resolved (a dot segment, a
/// backslash) goes to its front page.
#[must_use]
pub fn classroom_redirect_path(path: &str, search: &str) -> String {
    let clean = format!("/{}", path.trim_matches('/'));
    if clean.contains('\\') || clean.split('/').any(is_dot_segment) {
        return CLASSROOM_PATH.to_owned();
    }
    if is_classroom_path(&clean) {
        return format!("{clean}{search}");
    }
    let clean = if clean == "/" { "" } else { &clean };
    format!("{CLASSROOM_PATH}{clean}{search}")
}

/// The whole address. The parser has the last word: whatever the path became, it is still `/classroom` on our origin.
#[must_use]
pub fn classroom_redirect_url(app_url: Option<&str>, path: &str, search: &str) -> Option<String> {
    let origin = Url::parse(app_url?).ok()?.origin().ascii_serialization();
    let path = classroom_redirect_path(path, search);
    let url = Url::parse(&format!("{origin}{path}")).ok()?;
    if url.origin().ascii_serialization() == origin && is_classroom_path(url.path()) {
        return Some(url.into());
    }
    Some(format!("{origin}{CLASSROOM_PATH}"))
}

/// The address teachers share and print. `app_url`: `NEXT_PUBLIC_APP_URL`.
#[must_use]
pub fn classroom_address(app_url: Option<&str>) -> String {
    let host = classroom_host(app_url);
    match app_url.map(Url::parse) {
        Some(Ok(url)) if !host.is_empty() => format!("{}://{host}", url.scheme()),
        _ => CLASSROOM_PATH.to_owned(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn addresses_as_in_typescript() {
        let mut seen = [0; 3];
        let files = [
            include_str!("../tests/fixtures/area-classroom-2-host-1.jsonl"),
            include_str!("../tests/fixtures/area-classroom-2-host-2.jsonl"),
        ];
        for line in files.iter().flat_map(|file| file.lines()) {
            let case: Value = js_compat::json::parse(line).unwrap();
            let (app, one, two) = (case[1].as_str(), case[2].as_str(), case[3].as_str());
            match case[0].as_str().unwrap() {
                "address" => {
                    let ours = json!([classroom_host(app), classroom_address(app)]);
                    assert_eq!(ours, case[2], "{line}");
                    seen[0] += 1;
                }
                "isHost" => {
                    assert_eq!(is_classroom_host(one, app), case[3], "{line}");
                    seen[1] += 1;
                }
                "redirect" => {
                    let (path, search) = (one.unwrap(), two.unwrap());
                    let ours = json!([
                        classroom_redirect_path(path, search),
                        classroom_redirect_url(app, path, search),
                        is_classroom_path(path),
                    ]);
                    assert_eq!(ours, case[4], "{line}");
                    seen[2] += 1;
                }
                _ => {}
            }
        }
        assert!(seen[0] > 10 && seen[1] > 40 && seen[2] > 200, "{seen:?}");
    }
}
