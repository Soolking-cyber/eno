//! `src/lib/city-short.ts`; unit `shared:lib#8`, note `shared-lib-8.md`.
//!
//! The English of an administrative place name without a translator; the rest of the file is for cards and is not here. The patterns of TypeScript are read by hand here, so
//! that no text costs more than its length; only Unicode's classes come from `regress`.

use std::sync::LazyLock;

use js_compat::text::{is_space, nfc, nfd, trim, trim_end, trim_start};
use regress::Regex;

/// `^\p{Lu}\p{L}*$`. `None` only if it does not compile, and a test says it does.
static CAPITALISED: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"^\p{Lu}\p{L}*$", "u").ok());

fn is_capitalised(word: &str) -> bool {
    CAPITALISED
        .as_ref()
        .is_some_and(|capitalised| capitalised.find(word).is_some())
}

/// `split(/\s*,\s*/)`: the outer ends keep their white space.
fn comma_parts(s: &str) -> Vec<&str> {
    let last = s.matches(',').count();
    s.split(',')
        .enumerate()
        .map(|(i, part)| {
            let part = if i > 0 { trim_start(part) } else { part };
            if i < last { trim_end(part) } else { part }
        })
        .collect()
}

/// `NFD`, without the accents and with a plain d. Text that is still decomposed then (Hangul) stays so, as in TypeScript.
fn unaccent(s: &str) -> String {
    nfd(s)
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'đ' => 'd',
            'Đ' => 'D',
            c => c,
        })
        .collect()
}

/// `s` without `word` at its start, whatever the case. `word` is in small letters.
fn after_word<'a>(s: &'a str, word: &str) -> Option<&'a str> {
    let mut rest = s.chars();
    for want in word.chars() {
        let mut small = rest.next()?.to_lowercase();
        if small.next() != Some(want) || small.next().is_some() {
            return None;
        }
    }
    Some(rest.as_str())
}

const WARD_LEVELS: [&str; 3] = ["phường", "xã", "thị trấn"];

/// `^(?:Phường|Xã|Thị trấn)\s`
fn starts_with_ward(s: &str) -> bool {
    WARD_LEVELS
        .iter()
        .any(|level| after_word(s, level).is_some_and(|rest| rest.starts_with(is_space)))
}

const OPENING: [char; 2] = ['(', '（'];
const CLOSING: [char; 2] = [')', '）'];

/// `.` of a pattern stops at these.
fn has_line_end(s: &str) -> bool {
    s.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
}

/// The English name of a text that is one administrative place and nothing more: a number, or at most three capitalised words.
fn admin_level_en(segment: &str) -> Option<String> {
    let t = trim(segment);
    let spaced = |level| after_word(t, level).filter(|rest| rest.starts_with(is_space));
    let (label, name) = [
        ("quận", "District"),
        ("huyện", "District"),
        ("phường", "Ward"),
        ("xã", "Commune"),
        ("thị trấn", "Town"),
        ("thị xã", "Town"),
        ("tỉnh", "Province"),
        ("thành phố", "City"),
    ]
    .into_iter()
    .find_map(|(level, label)| Some((label, spaced(level)?)))
    .or_else(|| Some(("City", after_word(t, "tp.")?)))?;
    let name = trim_start(name);
    if name.is_empty() || has_line_end(name) {
        return None;
    }
    if name.len() <= 2 && name.bytes().all(|b| b.is_ascii_digit()) {
        return Some(format!("{label} {name}"));
    }
    let words: Vec<&str> = name
        .split(is_space)
        .filter(|word| !word.is_empty())
        .take(4)
        .collect();
    (words.len() <= 3 && words.into_iter().all(is_capitalised))
        .then(|| format!("{} {label}", unaccent(name)))
}

/// The English of a location made only of administrative names, else `None`: a seller's own words go to the translator.
#[must_use]
pub fn admin_place_en(text: Option<&str>) -> Option<String> {
    let text = nfc(text.filter(|text| !text.is_empty())?);
    let segments = comma_parts(trim(&text));
    if segments.iter().any(|segment| starts_with_ward(segment)) {
        return None;
    }
    let english = segments.into_iter().map(|segment| {
        let Some(at) = segment.find(BRACKETS) else {
            return admin_level_en(segment);
        };
        let inner = segment[at..]
            .strip_prefix(OPENING)?
            .strip_suffix(CLOSING)
            .filter(|inner| !inner.contains(BRACKETS))?;
        let head = admin_level_en(&segment[..at])?;
        Some(format!("{head} ({})", admin_level_en(inner)?))
    });
    Some(english.collect::<Option<Vec<_>>>()?.join(", "))
}

const BRACKETS: [char; 4] = ['(', ')', '（', '）'];

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// The recorded answers of `adminPlaceEn`: a line is `[function, [arguments], answer]`.
    #[test]
    fn answers_as_typescript() {
        assert!(CAPITALISED.is_some());
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib-8-places.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            assert_eq!(case[0], "adminPlaceEn");
            let got: Value = admin_place_en(case[1][0].as_str()).into();
            assert_eq!(got, case[2], "{line}");
            seen += 1;
        }
        assert!(seen > 0);
    }

    #[test]
    fn hostile_text_ends_soon() {
        for piece in [" ", "(", ",", "( ", " ,", "(Phường ", "Quận ", "a", "()"] {
            let long = piece.repeat(200_000 / piece.len());
            let started = std::time::Instant::now();
            let _ = admin_place_en(Some(&long));
            let took = started.elapsed();
            assert!(took.as_secs() < 10, "{piece:?}: {took:?}");
        }
    }
}
