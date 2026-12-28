use std::{collections::HashSet, sync::LazyLock};

use js_compat::url::encode_component;
use serde_json::{Value, json};

/// `REVALIDATE_CAP` is 3000 paths a call and the body may have 256 KB. Two thirds of both, so that nobody has to count exactly.
const PATHS_A_CALL: usize = 2000;
const BYTES_A_CALL: usize = 170_000;
const TAGS_A_CALL: usize = 100;
const LONGEST_PATH: usize = 256;
const LONGEST_TAG: usize = 128;
const BROWSE_HOME: &str = "browse-home";
const PAGED: &str = "c-paged:";

/// A group of pages. The type Next needs goes with it, so the wrong pair, which would refresh nothing, cannot be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pattern {
    /// Every listing page.
    Listings,
    /// Every category page with its later pages and districts.
    Categories,
    /// Every year of the school awards.
    SchoolAwards,
}

impl Pattern {
    fn json(self) -> Value {
        let (path, kind) = match self {
            Self::Listings => ("/listings/[id]", "layout"),
            Self::Categories => ("/c/[category]", "layout"),
            Self::SchoolAwards => ("/schools/awards/[year]", "page"),
        };
        json!({ "path": path, "type": kind })
    }
}

/// The pages a write has changed: `revalidatePublicPath` for each. Every entry counts once, in the order it was added.
///
/// Plain paths only, without a language: Next adds the languages, and `/c/x` takes its later pages along. An entry that can be no page is
/// logged and left out, because Next refuses a whole call for one of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Purge {
    paths: Vec<String>,
    patterns: Vec<Pattern>,
    tags: Vec<String>,
    known: HashSet<String>,
}

impl Purge {
    pub fn path(&mut self, path: &str) {
        if !is_purge_path(path) {
            // Not the path itself: it can hold what a visitor typed.
            tracing::warn!(
                length = path.len(),
                "a page that cannot exist was not refreshed"
            );
        } else if self.known.insert(path.to_owned()) {
            self.paths.push(path.to_owned());
        }
    }

    pub fn listing(&mut self, id: &str) {
        self.path(&format!("/listings/{}", encode_component(id)));
    }

    pub fn seller(&mut self, id: &str) {
        self.path(&format!("/sellers/{}", encode_component(id)));
    }

    /// The page of a category by its slug, with all its later pages and districts.
    pub fn category(&mut self, slug: &str) {
        self.path(&format!("/c/{}", encode_component(slug)));
    }

    pub fn pattern(&mut self, pattern: Pattern) {
        if !self.patterns.contains(&pattern) {
            self.patterns.push(pattern);
        }
    }

    /// The later pages of a category without its first one.
    pub fn later_pages(&mut self, slug: &str) {
        self.tag(format!("{PAGED}{slug}"));
    }

    /// The browse data of the home page.
    pub fn browse_home(&mut self) {
        self.tag(BROWSE_HOME.to_owned());
    }

    fn tag(&mut self, tag: String) {
        if !is_purge_tag(&tag) {
            tracing::warn!(
                length = tag.len(),
                "a tag that cannot exist was not expired"
            );
        } else if !self.tags.contains(&tag) {
            self.tags.push(tag);
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.patterns.is_empty() && self.tags.is_empty()
    }

    /// The bodies of the calls.
    pub(crate) fn batches(&self) -> Vec<String> {
        let mut batches = Vec::new();
        let mut paths = Vec::new();
        let mut bytes = 0;
        for path in &self.paths {
            if paths.len() == PATHS_A_CALL || bytes + path.len() > BYTES_A_CALL {
                batches.push((std::mem::take(&mut paths), vec![], &[][..]));
                bytes = 0;
            }
            // With its quotes and comma.
            bytes += path.len() + 3;
            paths.push(path);
        }
        let mut tags = self.tags.chunks(TAGS_A_CALL);
        let patterns: Vec<Value> = self.patterns.iter().map(|pattern| pattern.json()).collect();
        let first = tags.next().unwrap_or_default();
        if !paths.is_empty() || !patterns.is_empty() || !first.is_empty() {
            batches.push((paths, patterns, first));
        }
        batches.extend(tags.map(|tags| (vec![], vec![], tags)));
        let body = |(paths, patterns, tags)| {
            json!({ "paths": paths, "patterns": patterns, "tags": tags }).to_string()
        };
        batches.into_iter().map(body).collect()
    }
}

/// Every first part of a path that is a language, and `api`.
static NOT_PUBLIC: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let file = include_str!("../../../contract/languages.json");
    let file: Value = serde_json::from_str(file).unwrap_or_default();
    let variants = file["variants"].as_array().into_iter().flatten();
    let folders = file["folders"].as_object().into_iter().flatten();
    variants
        .chain(folders.map(|(_, folder)| folder))
        .filter_map(Value::as_str)
        .chain(["api"])
        .map(str::to_owned)
        .collect()
});

/// `isPurgePath`
fn is_purge_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix('/') else {
        return false;
    };
    let word = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
    let part = |part: &str| {
        part.bytes().next().is_some_and(word) && part.bytes().all(|b| word(b) || b == b'.')
    };
    let first = rest.split('/').next().unwrap_or_default();
    path.len() <= LONGEST_PATH
        && (rest.is_empty() || rest.split('/').all(part))
        && !NOT_PUBLIC.contains(&first.to_ascii_lowercase())
}

/// `isPurgeTag`
fn is_purge_tag(tag: &str) -> bool {
    let slug = |slug: &str| {
        let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
        slug.split('-')
            .all(|part| !part.is_empty() && part.bytes().all(plain))
    };
    tag == BROWSE_HOME || (tag.len() <= LONGEST_TAG && tag.strip_prefix(PAGED).is_some_and(slug))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The cases of `src/app/api/internal/purge/route.test.ts` and of the porting note.
    #[test]
    fn a_page_is_what_next_takes_for_one() {
        let longest = format!("/{}", "a".repeat(255));
        for path in [
            "/",
            "/search",
            "/c/teachers/d7",
            "/listings/cmA_1-x",
            "/schools/a.b",
            "/schools/a..b",
            "/english",
            "/admin/users",
            "/_x",
            &longest,
        ] {
            assert!(is_purge_path(path), "{path}");
        }
        for path in [
            "",
            "schools",
            "//schools",
            "/schools/",
            "/schools?page=2",
            "/schools#x",
            "/a//b",
            "/../x",
            "/a/..",
            "/c/[category]",
            "/c/x/~p/2",
            "/en",
            "/vi/schools",
            "/ko/schools",
            "/zh-hans/schools",
            "/zh-Hans/schools",
            "/api/me",
            "/API",
            "/EN/x",
            "/.well-known",
            "/id",
            "/a%2Fb",
            "/a b",
            "/a\n",
            "/é",
            &format!("{longest}a"),
        ] {
            assert!(!is_purge_path(path), "{path}");
        }
        for tag in [
            "browse-home",
            "c-paged:rentals",
            "c-paged:furniture-appliances",
        ] {
            assert!(is_purge_tag(tag), "{tag}");
        }
        for tag in [
            "",
            "c-paged:",
            "c-paged:a b",
            "c-paged:A",
            "c-paged:a--b",
            "hcmc-rent-index",
            "_N_T_/layout",
            "browse-home ",
        ] {
            assert!(!is_purge_tag(tag), "{tag}");
        }
        assert!(NOT_PUBLIC.len() > 20);
    }

    #[test]
    fn a_page_that_cannot_be_is_left_out_and_the_rest_goes() {
        let mut pages = Purge::default();
        for id in ["a1", "a/b", "a1", "é", "../x", "b2"] {
            pages.listing(id);
        }
        pages.category("jobs");
        pages.later_pages("Jobs");
        pages.browse_home();
        pages.browse_home();
        pages.pattern(Pattern::Categories);
        pages.pattern(Pattern::Categories);
        assert_eq!(
            pages.batches(),
            [
                r#"{"paths":["/listings/a1","/listings/b2","/c/jobs"],"patterns":[{"path":"/c/[category]","type":"layout"}],"tags":["browse-home"]}"#
            ]
        );
        assert!(!pages.is_empty() && Purge::default().is_empty());
        assert!(Purge::default().batches().is_empty());
    }

    #[test]
    fn no_call_is_larger_than_next_takes() {
        let mut pages = Purge::default();
        for n in 0..5000 {
            pages.path(&format!("/{n:0>250}"));
        }
        for n in 0..250 {
            pages.later_pages(&format!("s{n}"));
        }
        let batches = pages.batches();
        let mut paths = 0;
        let mut tags = 0;
        for batch in &batches {
            assert!(batch.len() < 256 * 1024);
            let batch: Value = serde_json::from_str(batch).unwrap();
            let size = |name: &str| batch[name].as_array().unwrap().len();
            assert!(size("paths") <= 3000 && size("tags") <= 100);
            assert!(size("paths") + size("tags") > 0);
            paths += size("paths");
            tags += size("tags");
        }
        assert_eq!((paths, tags), (5000, 250));
    }
}
