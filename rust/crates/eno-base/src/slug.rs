//! `src/lib/slug.ts`; unit `shared:lib#54`, note `shared-lib-54.md`.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::{nfd, to_lower_case};

/// Lower case, no Vietnamese marks, `đ` as `d`, every other run that is not `a-z0-9` one dash, none at an end.
#[must_use]
pub fn slugify(s: &str) -> String {
    let mut slug = String::new();
    let mut gap = false;
    for c in nfd(&to_lower_case(s)).chars() {
        match c {
            '\u{300}'..='\u{36f}' => {}
            'a'..='z' | '0'..='9' | 'đ' => {
                if gap && !slug.is_empty() {
                    slug.push('-');
                }
                gap = false;
                slug.push(if c == 'đ' { 'd' } else { c });
            }
            _ => gap = true,
        }
    }
    slug
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn slugs_are_the_typescripts() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-54-slug.jsonl").lines() {
            let (input, out): (String, String) = serde_json::from_str(line).unwrap();
            assert_eq!(slugify(&input), out, "{input:?}");
            n += 1;
        }
        assert!(n > 800, "{n}");
    }
}
