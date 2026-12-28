//! `src/lib/category-pages.ts`: page 2 and later of a category. Outside the page is in the query (`/c/jobs?page=2`), inside in the path
//! (`/c/jobs/~p/2`), because a stored page cannot read its query.
//!
//! What only the pages use stays in TypeScript: the head of a later page, its links, the number of pages.

#![warn(unused, clippy::all, clippy::todo)]

pub const PAGE_PARAM: &str = "page";
/// ⛔ Never in a public address: a path that names it is a 404.
pub const PAGE_SEGMENT: &str = "~p";
/// 4,800 listings. A later page is a 404 before any render, so that no crawler walks into thousands of deep reads.
pub const MAX_CATEGORY_PAGE: u32 = 200;

/// The tag on every later page of a category and of its districts. A purge of one of them expires them all.
#[must_use]
pub fn paged_tag(slug: &str) -> String {
    format!("c-paged:{slug}")
}

/// Where a public path is rendered: unchanged, the inner path of a later page, or `None` for a 404. A value of `page` that is no page
/// number means page 1.
#[must_use]
pub fn category_render_path(path: &str, pairs: &[(String, String)]) -> Option<String> {
    let unchanged = || Some(path.to_owned());
    let Some(rest) = path.strip_prefix("/c/") else {
        return unchanged();
    };
    let named: Vec<&str> = rest
        .split('/')
        .take_while(|segment| !segment.is_empty())
        .collect();
    let inner = |segment: &&str| [PAGE_SEGMENT, "%7Ep", "%7ep"].contains(segment);
    if named.iter().skip(1).any(inner) {
        return None;
    }
    let is_category = matches!(named.len(), 1 | 2) && rest.split('/').count() == named.len();
    let page = pairs.iter().find(|(key, _)| key == PAGE_PARAM);
    let Some((_, page)) = page.filter(|(_, page)| is_category && is_whole(page)) else {
        return unchanged();
    };
    match page.parse::<u32>() {
        Ok(1) => unchanged(),
        Ok(2..=MAX_CATEGORY_PAGE) => Some(format!("{path}/{PAGE_SEGMENT}/{page}")),
        _ => None,
    }
}

/// `^[1-9]\d*$`
fn is_whole(text: &str) -> bool {
    !text.starts_with('0') && !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use js_compat::url::parse_query;
    use serde::de::DeserializeOwned;

    use super::*;
    use crate::browse_route::names_browse;

    /// The cases of `oracle/pure.ts`, a part of them. `SHARED_LIB_7` names a folder with the unpacked `oracle/full/*.jsonl.gz`.
    pub(crate) fn recorded<T: DeserializeOwned>(name: &str, part: &str) -> Vec<T> {
        let all = std::env::var("SHARED_LIB_7")
            .map(|folder| std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap());
        let cases: Vec<T> = all
            .as_deref()
            .unwrap_or(part)
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        eprintln!("{name}: {} cases", cases.len());
        cases
    }

    #[test]
    fn paths_as_in_typescript() {
        let cases: Vec<(String, String, Option<String>, bool)> = recorded(
            "render",
            include_str!("../tests/fixtures/shared-lib-7-render.jsonl"),
        );
        let (mut refused, mut paged, mut hidden) = (0, 0, 0);
        for (path, query, rendered, browse) in &cases {
            let got = category_render_path(path, &parse_query(query));
            assert_eq!(got, *rendered, "{path:?} {query}");
            assert_eq!(names_browse(path), *browse, "{path:?}");
            refused += u32::from(got.is_none());
            paged += u32::from(got.is_some_and(|got| got != *path));
            hidden += u32::from(*browse);
        }
        assert!(refused > 50 && paged > 20 && hidden > 20);
        assert_eq!(paged_tag("jobs"), "c-paged:jobs");
    }
}
