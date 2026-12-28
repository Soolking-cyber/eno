//! `src/lib/phone.ts`; unit `shared:lib#39`, note `shared-lib-39.md`.
//!
//! One form for a phone number, and the search for numbers in free text: contact details stay off public listings. A Vietnamese number
//! (0 or 84, then 2 to 9), any `+` with digits, full-width digits, dots between the digits, and digits spelled in English or Vietnamese.
//! ⛔ A price is not a number: dots and commas alone never make one.

#![warn(unused, clippy::all, clippy::todo)]

use std::{borrow::Cow, ops::Range, sync::LazyLock};

use js_compat::text::{to_lower_case, trim};
use regress::{Match, Regex};

use crate::fold::fold;

/// The character before a number is part of the match, the number itself is group 1 or 2: read it with [`number_of`].
struct Rules {
    embedded: Regex,
    dotted: Regex,
    /// The first two for taking a number out: as few digits as it takes to end where no digit follows.
    span: Regex,
    dotted_span: Regex,
    letter_or_number: Regex,
}

impl Rules {
    fn new() -> Result<Self, regress::Error> {
        Ok(Self {
            embedded: Regex::new(
                r"(?:^|[^\d+])((?:\+?84|0)[\s-]?[2-9](?:[\s-]?\d){7,9})|(\+\d(?:[\s-]?\d){7,})",
            )?,
            dotted: Regex::new(r"(?:^|\D)((?:84|0)[2-9]\d{8})(?!\d)")?,
            span: Regex::new(
                r"(?:^|[^\d+])((?:\+?84|0)[\s-]?[2-9](?:[\s-]?\d){7,9}?)(?!\d)|(\+\d(?:[\s-]?\d){7,14}?)(?!\d)",
            )?,
            dotted_span: Regex::new(r"(?:^|[^\d.·])((?:84|0)[2-9](?:[.·]?\d){8})(?![.·]?\d)")?,
            letter_or_number: Regex::with_flags(r"^[\p{L}\p{N}]$", "u")?,
        })
    }
}

/// The patterns are fixed and a test compiles them, so they are always there.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    Rules::new()
        .inspect_err(|error| tracing::error!(%error, "[phone] a pattern cannot be read"))
        .ok()
});

/// Digits spelled in English and Vietnamese, with and without their marks.
const DIGIT_WORDS: [&str; 36] = [
    "zero", "oh", "o", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    "không", "khong", "một", "mot", "mốt", "hai", "ba", "bốn", "bon", "tư", "tu", "năm", "nam",
    "lăm", "lam", "sáu", "sau", "bảy", "bay", "bẩy", "tám", "tam", "chín", "chin",
];
/// So many in a row are somebody dictating a number.
const DICTATED: usize = 7;

/// The same without marks, for digits and words mixed. No "o": it is a letter too often.
/// ⚠️ `constructor` counts because TypeScript looks the word up in a plain object.
const NUMBER_WORDS: [&str; 25] = [
    "zero",
    "oh",
    "linh",
    "khong",
    "one",
    "mot",
    "two",
    "hai",
    "three",
    "ba",
    "four",
    "bon",
    "tu",
    "five",
    "nam",
    "lam",
    "six",
    "sau",
    "seven",
    "bay",
    "eight",
    "tam",
    "nine",
    "chin",
    "constructor",
];

fn digits(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

/// The form the site stores: `+84901234567`. Empty when there is no digit.
#[must_use]
pub fn normalize_phone(raw: &str) -> String {
    let d = digits(raw);
    match d.strip_prefix('0') {
        Some(rest) => format!("+84{rest}"),
        None if d.is_empty() => d,
        None => format!("+{d}"),
    }
}

/// The same without the `+`, as the sign-in service stores it.
#[must_use]
pub fn normalize_phone_no_plus(raw: &str) -> String {
    normalize_phone(raw).trim_start_matches('+').to_owned()
}

/// Full-width digits (`０９…`) as ordinary ones.
fn ascii_digits(s: &str) -> Cow<'_, str> {
    let wide = |c: char| ('０'..='９').contains(&c);
    if !s.contains(wide) {
        return s.into();
    }
    let ascii = |c: char| {
        let digit = (c as u32).wrapping_sub('０' as u32);
        char::from_digit(digit, 10).unwrap_or(c)
    };
    s.chars().map(ascii).collect::<String>().into()
}

/// `[\p{L}\p{N}]`. Rust's own answer also takes some marks; none of them is in the two ranges that Vietnamese needs.
fn is_letter_or_number(rules: &Rules, c: char) -> bool {
    c.is_alphanumeric()
        && (matches!(c, '\0'..='\u{24f}' | '\u{1e00}'..='\u{1eff}')
            || rules
                .letter_or_number
                .find(c.encode_utf8(&mut [0; 4]))
                .is_some())
}

fn has_spelled_digit_run(rules: &Rules, text: &str) -> bool {
    let lower = to_lower_case(text);
    let mut run = 0;
    lower
        .split(|c| !is_letter_or_number(rules, c))
        .filter(|word| !word.is_empty())
        .any(|word| {
            let spelled = DIGIT_WORDS.contains(&word);
            run = if spelled { run + 1 } else { 0 };
            run >= DICTATED
        })
}

/// Nine digits or more in a row of digits and number words, two of them words. Any other word begins anew.
fn has_mixed_number_run(folded: &str) -> bool {
    let (mut count, mut words) = (0, 0);
    folded
        .split(|c: char| !matches!(c, 'a'..='z' | '0'..='9'))
        .filter(|word| !word.is_empty())
        .any(|word| {
            if word.bytes().all(|b| b.is_ascii_digit()) {
                count += word.len();
            } else if NUMBER_WORDS.contains(&word) {
                count += 1;
                words += 1;
            } else {
                (count, words) = (0, 0);
            }
            words >= 2 && count >= 9
        })
}

fn without_dots(s: &str) -> String {
    s.replace(['.', '·'], "")
}

fn number_of(m: &Match) -> Option<Range<usize>> {
    m.group(1).or_else(|| m.group(2))
}

/// Whether a phone number is in the text, written in digits or in words.
#[must_use]
pub fn contains_phone_number(text: &str) -> bool {
    let Some(rules) = RULES.as_ref().filter(|_| !text.is_empty()) else {
        return false;
    };
    let norm = ascii_digits(text);
    rules.embedded.find(&norm).is_some()
        || has_spelled_digit_run(rules, &norm)
        || has_mixed_number_run(&fold(&norm))
        // Only the dots go: with the spaces, two numbers side by side would become one.
        || rules.dotted.find(&without_dots(&norm)).is_some()
}

/// The first number of a text in digits, without `+`, for a link that dials it. `None` also for one that is only spelled: a wrong number
/// is worse than none.
/// ⚠️ Digits that follow are taken along ("0901234567 2 phòng" gives a 2 too many), as in TypeScript. [`find_phone_spans`] does not.
#[must_use]
pub fn extract_phone_number(text: &str) -> Option<String> {
    let rules = RULES.as_ref()?;
    let norm = ascii_digits(text);
    let first = |pattern: &Regex, text: &str| {
        let number = number_of(&pattern.find(text)?)?;
        text.get(number).map(normalize_phone_no_plus)
    };
    let found =
        first(&rules.embedded, &norm).or_else(|| first(&rules.dotted, &without_dots(&norm)))?;
    (8..=15).contains(&found.len()).then_some(found)
}

/// Where the numbers written in digits are, in bytes of `text`, in their order: what a seller is offered to take out. ⚠️ Spelled ones have
/// no place, so ask [`contains_phone_number`] again about what is left.
#[must_use]
pub fn find_phone_spans(text: &str) -> Vec<Range<usize>> {
    let Some(rules) = RULES.as_ref() else {
        return Vec::new();
    };
    let norm = ascii_digits(text);
    let with_plus = |number: &Range<usize>| {
        let before = number.start.checked_sub(1);
        let plus = before.filter(|at| norm.as_bytes().get(*at) == Some(&b'+'));
        plus.unwrap_or(number.start)..number.end
    };
    let mut spans: Vec<Range<usize>> = rules
        .span
        .find_iter(&norm)
        .filter_map(|m| number_of(&m))
        .map(|number| with_plus(&number))
        .collect();
    for number in rules
        .dotted_span
        .find_iter(&norm)
        .filter_map(|m| m.group(1))
    {
        let taken = |span: &Range<usize>| number.start < span.end && number.end > span.start;
        if !spans.iter().any(taken) {
            spans.push(with_plus(&number));
        }
    }
    spans.sort_by_key(|span| span.start);
    if norm.len() != text.len() {
        // A full-width digit has three bytes here and one in `norm`.
        let mut starts = Vec::with_capacity(norm.len() + 1);
        for ((at, _), c) in text.char_indices().zip(norm.chars()) {
            starts.extend((0..c.len_utf8()).map(|byte| at + byte));
        }
        starts.push(text.len());
        let original = |at: usize| starts.get(at).copied().unwrap_or(text.len());
        for span in &mut spans {
            *span = original(span.start)..original(span.end);
        }
    }
    spans
}

/// Which app can take a code to this number: digits only, with 84 for one written the Vietnamese way. Not the stored form: nine bare digits
/// are a Vietnamese mobile here and stay as they are in [`normalize_phone`].
#[must_use]
pub fn normalize_phone_for_routing(raw: &str) -> String {
    let d = digits(raw);
    if let Some(rest) = d.strip_prefix('0') {
        return format!("84{rest}");
    }
    if d.len() == 9 && !d.starts_with("84") && !trim(raw).starts_with('+') {
        return format!("84{d}");
    }
    d
}

/// A Vietnamese mobile, from the answer of [`normalize_phone_for_routing`]: 84, one of 3 5 7 8 9, eight digits. Landlines cannot get a
/// message, and ten digits that begin with 84 are an American number.
#[must_use]
pub fn is_vietnamese_phone(n: &str) -> bool {
    let d = digits(n);
    d.len() == 11
        && d.strip_prefix("84")
            .is_some_and(|rest| rest.starts_with(['3', '5', '7', '8', '9']))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use js_compat::text::utf16_len;
    use serde::Deserialize;

    use super::*;

    /// `oracle/pure.ts`: the text, then what TypeScript answers. The spans are in UTF-16 units.
    #[derive(Deserialize)]
    struct Case(
        String,
        bool,
        Option<String>,
        Vec<(usize, usize)>,
        String,
        String,
        bool,
    );

    fn check(recording: &str) -> usize {
        let mut count = 0;
        for line in recording.lines() {
            let Case(text, contains, extract, spans, stored, routing, mobile) =
                serde_json::from_str(line).unwrap();
            assert_eq!(contains_phone_number(&text), contains, "contains {line}");
            assert_eq!(extract_phone_number(&text), extract, "extract {line}");
            let units = |at: usize| utf16_len(&text[..at]);
            let found = find_phone_spans(&text);
            let found: Vec<_> = found
                .iter()
                .map(|s| (units(s.start), units(s.end)))
                .collect();
            assert_eq!(found, spans, "spans {line}");
            assert_eq!(normalize_phone(&text), stored, "stored {line}");
            let bare = stored.strip_prefix('+').unwrap_or(&stored);
            assert_eq!(normalize_phone_no_plus(&text), bare, "{line}");
            assert_eq!(normalize_phone_for_routing(&text), routing, "{line}");
            assert_eq!(is_vietnamese_phone(&routing), mobile, "mobile {line}");
            count += 1;
        }
        count
    }

    #[test]
    fn answers_as_typescript() {
        let count = check(include_str!("../tests/fixtures/shared-lib-39-phone.jsonl"));
        assert!(count > 400, "{count}");
    }

    #[test]
    #[ignore = "needs the full recording: SHARED_LIB_39_FULL"]
    fn answers_as_typescript_in_full() {
        let path = std::env::var("SHARED_LIB_39_FULL").unwrap();
        let count = check(&std::fs::read_to_string(path).unwrap());
        println!("{count} texts");
        assert!(count > 50_000, "{count}");
    }

    /// The patterns run on every text a visitor sends.
    #[test]
    fn a_hostile_text_takes_no_time() {
        let begun = std::time::Instant::now();
        for part in [
            "0 ", "0-9 ", "+1 ", "09.", "o ", "một ", "8", "+", "\u{902}", "0 2 ",
        ] {
            let text = part.repeat(20_000 / part.len());
            std::hint::black_box((
                contains_phone_number(&text),
                extract_phone_number(&text),
                find_phone_spans(&text),
            ));
        }
        assert!(begun.elapsed().as_secs() < 5, "{:?}", begun.elapsed());
    }
}
