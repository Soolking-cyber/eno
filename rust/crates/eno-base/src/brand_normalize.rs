//! `src/lib/brand-normalize.ts`; unit `shared:lib#6`, note `shared-lib-6.md`.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::{nfd, to_lower_case};

/// Lower case without marks. `đ` and `ß` are letters of their own and stay.
fn plain(raw: &str) -> String {
    let mut text = nfd(&to_lower_case(raw));
    text.retain(|c| !matches!(c, '\u{300}'..='\u{36f}'));
    text
}

fn is_plain(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit()
}

/// The key by which two spellings are one brand: only a to z and digits are left.
#[must_use]
pub fn normalize_brand(raw: &str) -> String {
    let mut key = plain(raw);
    key.retain(is_plain);
    key
}

/// For an address: whatever is not a letter or a digit becomes one hyphen, none at the ends.
#[must_use]
pub fn brand_slugify(raw: &str) -> String {
    let text = plain(raw);
    let words: Vec<&str> = text
        .split(|c| !is_plain(c))
        .filter(|w| !w.is_empty())
        .collect();
    words.join("-")
}

/// The edits between two keys, for the guard against typing errors. It stops early once they must be more than `max`, and then answers
/// `max + 1`; ⚠️ without that, the true distance can be larger than `max + 1`. Callers only ask whether it is within `max`.
#[must_use]
pub fn levenshtein(a: &str, b: &str, max: usize) -> usize {
    if a == b {
        return 0;
    }
    let (a, b): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
    if a.len().abs_diff(b.len()) > max {
        return max + 1;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        // `above_left` and `left` are the neighbours of the cell that is written.
        let (mut above_left, mut left) = (i, i + 1);
        row[0] = left;
        let mut least = left;
        for (y, cell) in b.iter().zip(&mut row[1..]) {
            let change = above_left + usize::from(x != y);
            above_left = *cell;
            left = change.min(left + 1).min(*cell + 1);
            *cell = left;
            least = least.min(left);
        }
        if least > max {
            return max + 1;
        }
    }
    row.last().copied().unwrap_or_default()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answers_as_typescript() {
        let n = crate::attr_match::tests::recorded("shared-lib-6-brands.jsonl", |name, given| {
            if name == "names" {
                let raw = given.as_str().unwrap();
                return json!([normalize_brand(raw), brand_slugify(raw)]);
            }
            let text = |i: usize| given[i].as_str().unwrap();
            let max = usize::try_from(given[2].as_u64().unwrap()).unwrap();
            json!(levenshtein(text(0), text(1), max))
        });
        assert!(n >= 400, "{n}");
    }
}
