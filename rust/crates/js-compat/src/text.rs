//! Strings measured and cut in UTF-16 units, JavaScript's white space, case and normalisation.

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};

/// `s.length`.
#[must_use]
pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// `s.slice(start, end)`; `None` is the end of the text. Half of a character outside the BMP becomes U+FFFD, which is what
/// JavaScript's lone surrogate turns into when it is sent or stored as UTF-8.
#[must_use]
pub fn utf16_slice(s: &str, start: isize, end: Option<isize>) -> String {
    let length = utf16_len(s);
    let index = |at: isize| {
        if at < 0 {
            length.saturating_sub(at.unsigned_abs())
        } else {
            at.unsigned_abs().min(length)
        }
    };
    let (from, to) = (index(start), end.map_or(length, index));
    let mut out = String::new();
    if from >= to {
        return out;
    }
    let mut at = 0;
    for c in s.chars() {
        let next = at + c.len_utf16();
        if at >= from && next <= to {
            out.push(c);
        } else if next > from && at < to {
            out.push(char::REPLACEMENT_CHARACTER);
        }
        at = next;
    }
    out
}

/// `s.slice(0, max)`.
#[must_use]
pub fn utf16_truncate(s: &str, max: usize) -> String {
    let mut units = 0;
    // Not through `utf16_slice`, which reads a long text twice to its end.
    for (at, c) in s.char_indices() {
        if units == max {
            return s[..at].to_owned();
        }
        units += c.len_utf16();
        if units > max {
            return format!("{}{}", &s[..at], char::REPLACEMENT_CHARACTER);
        }
    }
    s.to_owned()
}

/// `\s` in a regular expression, and what `trim()` removes: U+FEFF is white space here and U+0085 is not, the reverse of Rust.
#[must_use]
pub fn is_space(c: char) -> bool {
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}

/// `s.trim()`.
#[must_use]
pub fn trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `s.trimStart()`.
#[must_use]
pub fn trim_start(s: &str) -> &str {
    s.trim_start_matches(is_space)
}

/// `s.trimEnd()`.
#[must_use]
pub fn trim_end(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

/// `s.toLowerCase()`, also `toLocaleLowerCase('vi')`.
#[must_use]
pub fn to_lower_case(s: &str) -> String {
    s.to_lowercase()
}

/// `s.toUpperCase()`, also `toLocaleUpperCase('vi')`.
#[must_use]
pub fn to_upper_case(s: &str) -> String {
    s.to_uppercase()
}

/// `s.normalize('NFC')`.
#[must_use]
pub fn nfc(s: &str) -> String {
    ComposingNormalizerBorrowed::new_nfc()
        .normalize(s)
        .into_owned()
}

/// `s.normalize('NFD')`.
#[must_use]
pub fn nfd(s: &str) -> String {
    DecomposingNormalizerBorrowed::new_nfd()
        .normalize(s)
        .into_owned()
}

/// `s.normalize('NFKC')`.
#[must_use]
pub fn nfkc(s: &str) -> String {
    ComposingNormalizerBorrowed::new_nfkc()
        .normalize(s)
        .into_owned()
}

/// `s.normalize('NFKD')`.
#[must_use]
pub fn nfkd(s: &str) -> String {
    DecomposingNormalizerBorrowed::new_nfkd()
        .normalize(s)
        .into_owned()
}
