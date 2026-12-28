//! `src/lib/page-visits/shared.ts`; unit `area:page-visits#1`, note `area-page-visits-1.md`.
//!
//! What both sides share: which pages count, and what a page is called. The browser keeps the TypeScript.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::to_lower_case;

pub const PAGE_VISITS_ENDPOINT: &str = "/api/page-visits";
/// An email's link carries `?ref=mail`: those visits are also counted apart.
pub const MAIL_REF: &str = "mail";
pub const MAIL_MARK: &str = "#mail";

/// Pages behind an account, one person's own business, or with a code in the address: the first part of the path.
const PRIVATE: [&str; 16] = [
    "admin",
    "account",
    "appeal",
    "api",
    "auth",
    "classroom",
    "concierge",
    "dashboard",
    "disputes",
    "messages",
    "oauth",
    "onboard",
    "post",
    "reports",
    "saved",
    "signin",
];
const UNSUBSCRIBE: &str = "unsubscribe";

/// Is this page counted at all? `None`: no; else the path as it is counted.
#[must_use]
pub fn counted_path(path: &str) -> Option<String> {
    // `^\/[A-Za-z0-9\-._~%/]{0,180}$`
    let shaped = (1..=181).contains(&path.len())
        && path.starts_with('/')
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~%/".contains(&b));
    if !shaped || path.contains("//") {
        return None;
    }
    let trimmed = path.trim_end_matches('/');
    let page = if trimmed.is_empty() { "/" } else { trimmed };
    (!is_private(page)).then(|| page.to_owned())
}

fn is_private(page: &str) -> bool {
    let first = page
        .strip_prefix('/')
        .and_then(|rest| rest.split('/').next())
        .unwrap_or_default();
    PRIVATE.contains(&first)
        || first == UNSUBSCRIBE
        || (page.starts_with("/teachers/") && page != "/teachers/join")
        || page.ends_with("/edit")
}

/// The page's name in the table: its public path, with the subdomain in front on any site but the base one (`ucp:/`). `None`: a page
/// that is not counted. A `path` that is not a string is `None` here.
#[must_use]
pub fn visit_key(host: Option<&str>, base_host: &str, path: Option<&str>) -> Option<String> {
    let page = counted_path(path?)?;
    let host = host.filter(|host| !host.is_empty())?;
    if base_host.is_empty() {
        return None;
    }
    let lower = to_lower_case(host);
    let name = lower
        .strip_suffix(":80")
        .or_else(|| lower.strip_suffix(":443"))
        .unwrap_or(&lower);
    if name == base_host || name.strip_prefix("www.") == Some(base_host) {
        return Some(page);
    }
    let label = name.strip_suffix(base_host)?.strip_suffix('.')?;
    is_label(label).then(|| format!("{label}:{page}"))
}

/// `^[a-z0-9][a-z0-9-]{0,62}$`
fn is_label(label: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    label.len() <= 63
        && label.bytes().next().is_some_and(plain)
        && label.bytes().all(|b| plain(b) || b == b'-')
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde::Deserialize;

    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/area-page-visits-1-keys.jsonl");

    #[derive(Deserialize)]
    struct Case {
        h: Option<String>,
        b: String,
        p: Option<String>,
        c: Option<String>,
        k: Option<String>,
    }

    /// The answers of `countedPath` and `visitKey` of TypeScript.
    #[test]
    fn paths_and_keys_are_those_of_typescript() {
        let mut cases = 0;
        for line in FIXTURE.lines() {
            let case: Case = serde_json::from_str(line).unwrap();
            cases += 1;
            let counted = case.p.as_deref().and_then(counted_path);
            assert_eq!(counted, case.c, "{line}");
            let key = visit_key(case.h.as_deref(), &case.b, case.p.as_deref());
            assert_eq!(key, case.k, "{line}");
        }
        assert!(cases > 500, "{cases}");
    }
}
