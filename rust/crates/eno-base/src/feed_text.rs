//! `src/lib/feed-text.ts`; unit `shared:lib#17`, note `shared-lib-17.md`.
//!
//! Only what a server calls: `decodeEntities` and `cutText`. `feedDescription`, `crawlDescription` and `entityRepairs` are called by
//! importers alone, which stay TypeScript.

use std::sync::LazyLock;

use indexmap::IndexMap;
use js_compat::text::{nfc, to_lower_case};
use serde::Deserialize;

#[derive(Default, Deserialize)]
struct Tables {
    named: IndexMap<String, String>,
    /// The mark, and the letters HTML names with it.
    marked: IndexMap<String, (String, String)>,
}

#[derive(Deserialize)]
struct File {
    text: Tables,
}

fn read_tables() -> serde_json::Result<Tables> {
    serde_json::from_str::<File>(include_str!("../../../contract/feed.json")).map(|file| file.text)
}

/// The file is compiled in and a test reads it, so the empty tables are never served.
static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    read_tables().unwrap_or_else(|error| {
        tracing::error!(%error, "feed.json: text");
        Tables::default()
    })
});

/// `cutText(s, max)`: `s.slice(0, max)` in UTF-16 units, never ending on half of a surrogate pair.
#[must_use]
pub fn cut_text(s: &str, max: f64) -> String {
    // `slice` truncates toward zero, reads NaN as 0 and counts a negative end from the back; the casts saturate.
    let end = max.trunc();
    let limit = if end < 0.0 {
        js_compat::text::utf16_len(s).saturating_sub((-end) as usize)
    } else {
        end as usize
    };
    let mut units = 0;
    let stop = s.char_indices().find(|(_, c)| {
        units += c.len_utf16();
        units > limit
    });
    let kept = stop.map_or(s, |(at, _)| s.get(..at).unwrap_or(s));
    kept.to_owned()
}

/// Decoded to a fixed point, at most 64 passes. An unknown name is left as it is.
///
/// `&toString;` and `&valueOf;` are unknown names like any other.
#[must_use]
pub fn decode_entities(s: &str) -> String {
    let mut out = s.to_owned();
    for _ in 0..64 {
        match decode_once(&out) {
            Some(next) if next != out => out = next,
            _ => break,
        }
    }
    out
}

/// One pass of `&(#x[0-9a-f]{1,6}|#\d{1,7}|[a-z][a-z0-9]{1,7});` (flags `gi`); `None` when there is no `&` at all.
fn decode_once(s: &str) -> Option<String> {
    let mut parts = s.split('&');
    let mut out = String::from(parts.next()?);
    let mut any = false;
    // A reference holds no `&`, so each one lies inside one of these parts.
    for part in parts {
        any = true;
        let decoded = part
            .split_once(';')
            .and_then(|(name, rest)| Some((decode_reference(name)?, rest)));
        if let Some((decoded, rest)) = decoded {
            out.push_str(&decoded);
            out.push_str(rest);
        } else {
            out.push('&');
            out.push_str(part);
        }
    }
    any.then_some(out)
}

/// What stands for `&name;`, or `None` where the text stays.
fn decode_reference(name: &str) -> Option<String> {
    if let Some(number) = name.strip_prefix('#') {
        let (digits, radix, most) = match number.strip_prefix(['x', 'X']) {
            Some(hex) => (hex, 16, 6),
            None => (number, 10, 7),
        };
        if digits.is_empty() || digits.len() > most || !digits.chars().all(|c| c.is_digit(radix)) {
            return None;
        }
        let code = u32::from_str_radix(digits, radix).ok().filter(|n| *n > 0)?;
        // `from_u32` refuses the surrogates and what is past U+10FFFF.
        return char::from_u32(code).map(String::from);
    }
    let shape = (2..=8).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.bytes().all(|b| b.is_ascii_alphanumeric());
    if !shape {
        return None;
    }
    TABLES
        .named
        .get(name)
        .cloned()
        .or_else(|| accented(name))
        .or_else(|| TABLES.named.get(&to_lower_case(name)).cloned())
}

/// A letter followed by the name of its mark, as in `ccedil`, case for case.
fn accented(name: &str) -> Option<String> {
    let mut chars = name.chars();
    let letter = chars.next()?;
    let (mark, letters) = TABLES.marked.get(chars.as_str())?;
    if !letters.contains(letter) {
        return None;
    }
    let composed = nfc(&format!("{letter}{mark}"));
    (js_compat::text::utf16_len(&composed) == 1).then_some(composed)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    const CASES: &str = include_str!("../tests/fixtures/feed_text.jsonl");

    #[test]
    fn answers_as_the_typescript_does() {
        let mut count = 0;
        let full = std::env::var("ENO_FEED_FULL")
            .ok()
            .map(|dir| std::fs::read_to_string(format!("{dir}/feed_text.jsonl")).unwrap());
        for line in full.as_deref().unwrap_or(CASES).lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let text = case[1].as_str().unwrap();
            let want = case[3].as_str().unwrap();
            let got = match case[0].as_str().unwrap() {
                "decode" => decode_entities(text),
                _ => cut_text(text, case[2].as_f64().unwrap()),
            };
            assert_eq!(got, want, "{line}");
            count += 1;
        }
        assert!(count > 500, "{count}");
    }

    #[test]
    fn method_names_are_unknown_names() {
        assert_eq!(
            decode_entities("&toString; &valueOf;"),
            "&toString; &valueOf;"
        );
        assert_eq!(cut_text("ab\u{1f600}", f64::INFINITY), "ab\u{1f600}");
        assert_eq!(cut_text("ab", f64::NAN), "");
    }

    #[test]
    fn the_tables_are_read() {
        let tables = read_tables().unwrap();
        assert!(tables.named.len() > 80, "{}", tables.named.len());
        assert_eq!(tables.marked.len(), 13);
    }
}
