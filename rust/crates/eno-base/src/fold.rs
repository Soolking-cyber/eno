//! `src/lib/fold.ts`; unit `shared:lib#18`, note `shared-lib-18.md`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::{is_space, nfd, to_lower_case, trim};

/// Accent and case folding for search: lower case first, then NFD without the marks U+0300..U+036F, `đ` as `d`, every run of
/// white space one space, trimmed. The result is stored in `Listing.searchText`.
#[must_use]
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in nfd(&to_lower_case(s)).chars() {
        if ('\u{300}'..='\u{36f}').contains(&c) {
            continue;
        }
        if is_space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(if c == 'đ' { 'd' } else { c });
            in_space = false;
        }
    }
    trim(&out).to_owned()
}

/// `buildSearchText`: the parts that are there and not empty, joined by a space and folded.
#[must_use]
pub fn build_search_text(parts: &[Option<&str>]) -> String {
    let parts: Vec<&str> = parts
        .iter()
        .filter_map(|p| p.filter(|p| !p.is_empty()))
        .collect();
    fold(&parts.join(" "))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn as_the_typescript_folds() {
        let cases = include_str!("../tests/fixtures/fold.jsonl");
        let mut n = 0;
        for line in cases.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let parts: Vec<Option<&str>> = case["parts"]
                .as_array()
                .unwrap()
                .iter()
                .map(Value::as_str)
                .collect();
            assert_eq!(build_search_text(&parts), case["built"], "{line}");
            if let [Some(one)] = parts.as_slice() {
                assert_eq!(fold(one), case["built"], "{line}");
            }
            n += 1;
        }
        assert!(n > 500, "{n}");
    }
}
