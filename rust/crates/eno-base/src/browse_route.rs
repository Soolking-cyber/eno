//! `src/lib/browse-route.ts`: which page loads of `/?category=…` get a page of their own with the first results already in it, from the
//! hidden route `/~browse`.
//!
//! Only a reader's own page load does (`Sec-Fetch-Dest: document`): a navigation inside the app, a prefetch, a crawler or a script keeps
//! the cached home page, so that no query becomes a page to index or a render per visit.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use axum::http::{HeaderMap, Method};
use js_compat::url::stringify_query;

use crate::explorer_url_keys::MASK_KEYS;

/// ⛔ Never a public address: a path that [`names_browse`] is a 404.
pub const BROWSE_PATH: &str = "/~browse";
/// On the hourly copy of the home page's rows such a page draws; expired with the home page.
pub const BROWSE_HOME_TAG: &str = "browse-home";

/// Keys the route does not answer: other views, a photo search, and what takes a look-up.
const NOT_HERE: [&str; 6] = ["ward", "view", "match", "focus", "adpreview", "building"];
const MOST_QUERY: usize = 512;

/// Whether the query asks for filters the route answers: every key once, none it leaves to the page, not oversized.
#[must_use]
pub fn browse_query(pairs: &[(String, String)]) -> bool {
    let mut filters = false;
    let mut seen = HashSet::new();
    for (key, value) in pairs {
        let key = key.as_str();
        if !seen.insert(key) {
            return false;
        }
        if value.is_empty() {
            continue;
        }
        if NOT_HERE.contains(&key) {
            return false;
        }
        filters |=
            MASK_KEYS.contains(&key) || key.starts_with("attr_") || key.starts_with("range_");
    }
    // Written again as JavaScript writes it, which is ASCII.
    filters && stringify_query(pairs).len() <= MOST_QUERY
}

/// The whole rule. `enabled`: `ENO_BROWSE_SSR` is exactly `1`. `path`: without the language.
#[must_use]
pub fn serves_browse(
    enabled: bool,
    method: &Method,
    headers: &HeaderMap,
    path: &str,
    pairs: &[(String, String)],
) -> bool {
    let mut dest = headers.get_all("sec-fetch-dest").iter();
    // A repeated header is `document, document` to JavaScript.
    let document = dest.next().is_some_and(|dest| dest == "document") && dest.next().is_none();
    enabled
        && path == "/"
        && method == Method::GET
        && document
        && !headers.contains_key("rsc")
        && browse_query(pairs)
}

/// `NAMES_BROWSE`: a public path that names the hidden route, raw or percent-encoded.
#[must_use]
pub fn names_browse(path: &str) -> bool {
    ["/~browse", "/%7Ebrowse", "/%7ebrowse"]
        .iter()
        .filter_map(|route| path.strip_prefix(route))
        .any(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::http::{HeaderName, HeaderValue};
    use js_compat::url::parse_query;

    use super::*;
    use crate::category_pages::tests::recorded;

    #[test]
    fn queries_as_in_typescript() {
        let cases: Vec<(String, bool)> = recorded(
            "browse",
            include_str!("../tests/fixtures/shared-lib-7-browse.jsonl"),
        );
        for (query, answer) in &cases {
            assert_eq!(browse_query(&parse_query(query)), *answer, "{query}");
        }
        assert!(cases.iter().filter(|case| case.1).count() > 50);
    }

    #[test]
    fn requests_as_in_typescript() {
        type Request = (bool, String, String, String, Vec<(String, String)>, bool);
        let cases: Vec<Request> = recorded(
            "serves",
            include_str!("../tests/fixtures/shared-lib-7-serves.jsonl"),
        );
        let mut served = 0;
        for (enabled, method, path, query, sent, answer) in &cases {
            let mut headers = HeaderMap::new();
            for (name, value) in sent {
                // The server trims a value before a handler sees it, as `Headers` does.
                headers.append(
                    HeaderName::from_bytes(name.as_bytes()).unwrap(),
                    HeaderValue::from_str(value.trim()).unwrap(),
                );
            }
            let method = Method::from_bytes(method.as_bytes()).unwrap();
            let got = serves_browse(*enabled, &method, &headers, path, &parse_query(query));
            assert_eq!(
                got, *answer,
                "{enabled} {method} {path} {query} {headers:?}"
            );
            served += u32::from(got);
        }
        assert!(served > 1 && cases.len() == 864);
    }
}
