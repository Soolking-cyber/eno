//! `src/lib/mt-gate.ts`: may a machine translation be kept? It rejects, it never repairs.
//!
//! The faults of the TypeScript are kept (decision 3): "500gói" holds the quantity 50, because the pattern gives back a digit when a
//! letter follows. `listing-enrich.ts` asks the same questions of its own texts, so the parts are public.

#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashSet, sync::LazyLock};

use js_compat::{number, text};
use regress::Regex;

/// Why a translation was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MtReject {
    EntityLoss,
    LengthRatio,
    Boilerplate,
    Repetition,
    Empty,
    Untranslated,
}

impl MtReject {
    /// The word in the log.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EntityLoss => "entity-loss",
            Self::LengthRatio => "length-ratio",
            Self::Boilerplate => "boilerplate",
            Self::Repetition => "repetition",
            Self::Empty => "empty",
            Self::Untranslated => "untranslated",
        }
    }
}

struct Patterns {
    quantity: Regex,
    letters: Regex,
    letters_and_numbers: Regex,
    placeholder: Regex,
    opening: Regex,
}

/// A test uses each, so they are always there.
static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let made = |source, flags| {
        Regex::with_flags(source, flags)
            .inspect_err(|error| tracing::error!(%error, "[mt-gate] pattern"))
            .ok()
    };
    Some(Patterns {
        // The lookahead makes the unit a whole word.
        quantity: made(r"(\d+(?:[.,]\d+)*)\s*([A-Za-z]{1,4})?(?!\p{L})", "u")?,
        letters: made(r"\p{L}+", "u")?,
        letters_and_numbers: made(r"[\p{L}\p{N}]+", "u")?,
        placeholder: made(r"[{｛]\s*(\d+)\s*[}｝]", "")?,
        // How the box model begins a page it invents around a short input. Inside a sentence the words are ordinary.
        opening: made(
            r"^\s*(lời bài hát|đánh giá (về|tại)|xem thêm|tiếp theo|đạo diễn)\s*:",
            "iu",
        )?,
    })
});

/// Units that are the same symbol in every language. A word for a unit is translated, so it is not here.
const STABLE_UNITS: [&str; 49] = [
    "hp", "kw", "kwh", "wh", "mah", "ah", "gb", "tb", "mb", "kb", "ghz", "mhz", "khz", "kg", "mg",
    "ml", "km", "cm", "mm", "nm", "rpm", "fps", "mp", "mpx", "psi", "iso", "g", "m", "l", "w", "v",
    "a", "t", "mm2", "m2", "m3", "lb", "lbs", "oz", "ft", "in", "yd", "mi", "gal", "pt", "qt",
    "kt", "mph", "db",
];

/// Whether `raw` is grouped by thousands: 1.500.000 or 1,250.
fn is_grouping(raw: &str, group: char) -> bool {
    let digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    let mut parts = raw.split(group);
    let first = parts.next().unwrap_or_default();
    let mut rest = parts.peekable();
    rest.peek().is_some()
        && (1..=3).contains(&first.len())
        && digits(first)
        && rest.all(|part| part.len() == 3 && digits(part))
}

/// The value of a number as its language writes it. Vietnamese, and no language named, has "." for thousands, all others ",".
fn parse_number(raw: &str, lang: Option<&str>) -> String {
    let (group, decimal) = if matches!(lang, None | Some("vi")) {
        ('.', ',')
    } else {
        (',', '.')
    };
    let cut = raw
        .contains(group)
        .then(|| raw.rsplit_once(decimal))
        .flatten();
    let value = if let Some((whole, fraction)) = cut {
        if is_grouping(whole, group) {
            format!("{}.{fraction}", whole.replace(group, ""))
        } else {
            raw.to_owned()
        }
    } else if is_grouping(raw, group) {
        raw.replace(group, "")
    } else {
        // "1.0" is no grouping, so its separator is a decimal point in either language.
        raw.replace([group, decimal], ".")
    };
    let value = value.strip_suffix('.').unwrap_or(&value);
    let n = number::from_text(value);
    if n.is_finite() {
        number::to_string(n)
    } else {
        value.to_owned()
    }
}

/// A number in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quantity {
    /// Its value in its own language, and as written where that is another text.
    pub values: Vec<String>,
    pub raw: String,
    /// Lower case; empty when there is none that every language shares.
    pub unit: &'static str,
}

/// Every quantity of a text. `require_two_digits` leaves out what has one digit: a source, where "2" may rightly become "two".
#[must_use]
pub fn quantities_in(text: &str, lang: Option<&str>, require_two_digits: bool) -> Vec<Quantity> {
    let Some(patterns) = PATTERNS.as_ref() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for found in patterns.quantity.find_iter(text) {
        let part = |n| found.group(n).and_then(|range| text.get(range));
        let raw = part(1).unwrap_or_default();
        if require_two_digits && raw.bytes().filter(u8::is_ascii_digit).count() < 2 {
            continue;
        }
        let unit = part(2).unwrap_or_default();
        let known = STABLE_UNITS.iter().find(|u| u.eq_ignore_ascii_case(unit));
        let mut values = vec![parse_number(raw, lang)];
        if values.iter().all(|value| value != raw) {
            values.push(raw.to_owned());
        }
        out.push(Quantity {
            values,
            raw: raw.to_owned(),
            unit: known.copied().unwrap_or_default(),
        });
    }
    out
}

/// Whether every quantity of the source is still there. Each one takes the first of the translation that fits and is not taken; two units
/// that differ never fit.
#[must_use]
pub fn keeps_quantities(source: &[Quantity], hypothesis: &[Quantity]) -> bool {
    let mut left: Vec<Option<&Quantity>> = hypothesis.iter().map(Some).collect();
    source.iter().all(|s| {
        let fits = |h: &Quantity| {
            (s.unit.is_empty() || h.unit.is_empty() || s.unit == h.unit)
                && s.values.iter().any(|value| h.values.contains(value))
        };
        let place = left.iter_mut().find(|h| h.is_some_and(fits));
        place.is_some_and(|h| h.take().is_some())
    })
}

/// `\w` without the `u` flag.
fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The model codes of a text: letters and digits, at least one of each, joined by "-" or "_", or by "/" where the next part has a digit.
///
/// By hand, because the pattern of the TypeScript takes quadratic time on a long number:
/// `/\b[A-Za-z0-9]+(?:[-_][A-Za-z0-9]+|\/[A-Za-z0-9]*[0-9][A-Za-z0-9]*)*\b/g`
#[must_use]
pub fn codes_in(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let run_end = |from: usize| {
        let rest = bytes.get(from..).unwrap_or_default();
        from + rest
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric())
            .count()
    };
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(&first) = bytes.get(at) {
        let before = at.checked_sub(1).and_then(|i| bytes.get(i));
        if !first.is_ascii_alphanumeric() || before.is_some_and(|b| is_word(*b)) {
            at += 1;
            continue;
        }
        let mut last = run_end(at);
        // Where the match ends: a boundary, so not before a "_".
        let mut end = None;
        loop {
            let joint = bytes.get(last).copied();
            if joint != Some(b'_') {
                end = Some(last);
            }
            let next = run_end(last + 1);
            let part = bytes.get(last + 1..next).unwrap_or_default();
            let joins = match joint {
                Some(b'-' | b'_') => !part.is_empty(),
                Some(b'/') => part.iter().any(u8::is_ascii_digit),
                _ => false,
            };
            if !joins {
                break;
            }
            last = next;
        }
        let Some(end) = end else {
            at = last;
            continue;
        };
        let code = text.get(at..end).unwrap_or_default();
        let has = |kind: fn(&u8) -> bool| code.as_bytes().iter().any(kind);
        // "0HP" of "1.0HP" is the tail of a number, which the quantities compare.
        let tail = matches!(bytes.get(..at), Some([.., b'0'..=b'9', b'.' | b',']));
        if code.len() >= 3 && !tail && has(u8::is_ascii_alphabetic) && has(u8::is_ascii_digit) {
            out.push(code);
        }
        at = end;
    }
    out
}

/// Where a code may begin: not inside another one.
fn code_starts(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let starts = |at: usize| match bytes.get(..at) {
        Some([.., b'-']) => false,
        Some([.., b'0'..=b'9', b'/']) => false,
        Some([.., b]) => !is_word(*b),
        _ => true,
    };
    (0..bytes.len())
        .filter(|&at| bytes.get(at).is_some_and(u8::is_ascii_alphanumeric) && starts(at))
        .collect()
}

/// Whether `text` begins with the code, in either case, with or without white space between a digit and a letter, and the code ends there.
fn begins_with_code(text: &str, code: &str) -> bool {
    let mut rest = text;
    let mut before: Option<u8> = None;
    for want in code.bytes() {
        let seam = before.is_some_and(|b| {
            (b.is_ascii_digit() && want.is_ascii_alphabetic())
                || (b.is_ascii_alphabetic() && want.is_ascii_digit())
        });
        if seam {
            rest = text::trim_start(rest);
        }
        let Some((_, after)) = rest
            .split_at_checked(1)
            .filter(|(got, _)| got.as_bytes().eq_ignore_ascii_case(&[want]))
        else {
            return false;
        };
        rest = after;
        before = Some(want);
    }
    match rest.as_bytes() {
        [b'-', ..] | [b'/', b'0'..=b'9', ..] => false,
        [b, ..] => !is_word(*b),
        [] => true,
    }
}

/// Whether a code of [`codes_in`] stands in a translation, and not as a part of a longer one.
#[must_use]
pub fn keeps_code(hypothesis: &str, code: &str) -> bool {
    keeps_codes(hypothesis, &[code])
}

fn keeps_codes(hypothesis: &str, codes: &[&str]) -> bool {
    if codes.is_empty() {
        return true;
    }
    let starts = code_starts(hypothesis);
    let stands = |code: &str| {
        let at = |&at: &usize| hypothesis.get(at..);
        starts
            .iter()
            .filter_map(at)
            .any(|rest| begins_with_code(rest, code))
    };
    codes.iter().all(|code| stands(code))
}

/// Any letter with a mark that Vietnamese writes, also those it shares with French.
const VI_MARK: &str = "àáảãạăằắẳẵặâầấẩẫậèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵđÀÁẢÃẠĂẰẮẲẴẶÂẦẤẨẪẬÈÉẺẼẸÊỀẾỂỄỆÌÍỈĨỊÒÓỎÕỌÔỒỐỔỖỘƠỜỚỞỠỢÙÚỦŨỤƯỪỨỬỮỰỲÝỶỸỴĐ";

/// The model handed the input back, and it can be shown that the text had to change. A name such as "iPhone 15 Pro" may stay.
fn is_echo(patterns: &Patterns, source: &str, hypothesis: &str, target: Option<&str>) -> bool {
    let into_vietnamese = target == Some("vi");
    let marked = text::nfc(source).contains(|c| VI_MARK.contains(c));
    if marked == into_vietnamese {
        return false;
    }
    let words = patterns.letters.find_iter(source).filter(|word| {
        source
            .get(word.range())
            .is_some_and(|w| text::utf16_len(w) > 1)
    });
    let least = if into_vietnamese { 4 } else { 2 };
    if words.take(least).count() < least {
        return false;
    }
    let plain = |t: &str| {
        let t = text::to_lower_case(t);
        let found = patterns.letters_and_numbers.find_iter(&t);
        let words: Vec<&str> = found.filter_map(|word| t.get(word.range())).collect();
        words.join(" ")
    };
    plain(source) == plain(hypothesis)
}

/// What a model writes when it has lost its input.
fn is_boilerplate(hypothesis: &str) -> bool {
    let lower = hypothesis.to_ascii_lowercase();
    [
        "is designed to be used",
        "the following is a list",
        "the following is the list",
        "for the manufacture of",
        "in accordance with the provisions of",
    ]
    .iter()
    .any(|words| lower.contains(words))
}

/// How many characters a language needs for the same words, Latin script being 1.
fn density(lang: Option<&str>) -> f64 {
    match lang {
        Some("zh-Hans" | "zh-Hant") => 0.25,
        Some("ja") => 0.35,
        Some("ko") => 0.45,
        Some("km") => 0.6,
        Some("th") => 0.7,
        _ => 1.0,
    }
}

const BAND_LOW: f64 = 0.45;
const BAND_HIGH: f64 = 2.5;

fn words_of(t: &str) -> impl Iterator<Item = &str> {
    t.split(text::is_space).filter(|word| !word.is_empty())
}

/// The numbers in braces that stand for the values of a template, "{0}" or "｛0｝", in the order of a bare `sort()`.
fn numbered_placeholders<'a>(patterns: &Patterns, text: &'a str) -> Vec<&'a str> {
    let found = patterns.placeholder.find_iter(text);
    let mut numbers: Vec<&str> = found
        .filter_map(|m| m.group(1).and_then(|range| text.get(range)))
        .collect();
    numbers.sort_unstable();
    numbers
}

/// `gateTranslation`: `None` for a translation that may be kept. `short_ok` is for a text that is written to no shared cache: a line of
/// three words or fewer then gets a looser test of its length.
#[must_use]
pub fn gate_translation(
    source_text: &str,
    hypothesis: &str,
    target: Option<&str>,
    source: Option<&str>,
    short_ok: bool,
) -> Option<MtReject> {
    if text::trim(hypothesis).is_empty() {
        return Some(MtReject::Empty);
    }
    // Without the patterns nothing can be shown to be right.
    let Some(patterns) = PATTERNS.as_ref() else {
        return Some(MtReject::EntityLoss);
    };
    // Before the entities: an echo has them all.
    if is_echo(patterns, source_text, hypothesis, target) {
        return Some(MtReject::Untranslated);
    }
    let kept = keeps_quantities(
        &quantities_in(source_text, source, true),
        &quantities_in(hypothesis, target, false),
    ) && keeps_codes(hypothesis, &codes_in(source_text))
        && numbered_placeholders(patterns, source_text)
            == numbered_placeholders(patterns, hypothesis);
    if !kept {
        return Some(MtReject::EntityLoss);
    }

    let units = |t: &str| text::utf16_len(t) as f64;
    let (long, was) = (units(hypothesis), units(source_text));
    let expected = density(target) / density(source);
    let ratio = long / was.max(1.0);
    let short = short_ok && words_of(source_text).take(4).count() <= 3;
    let implausible = if short {
        ratio < expected * 0.2 || long > (was * expected * BAND_HIGH).max(24.0)
    } else {
        ratio < expected * BAND_LOW || ratio > expected * BAND_HIGH
    };
    if implausible {
        return Some(MtReject::LengthRatio);
    }

    // A longer text may truly begin "Đạo diễn: …".
    if is_boilerplate(hypothesis) || (short && patterns.opening.find(hypothesis).is_some()) {
        return Some(MtReject::Boilerplate);
    }

    let lower = text::to_lower_case(hypothesis);
    let words: Vec<&str> = words_of(&lower).collect();
    let distinct: HashSet<&str> = words.iter().copied().collect();
    if words.len() > 8 && (distinct.len() as f64) / (words.len() as f64) < 0.5 {
        return Some(MtReject::Repetition);
    }
    None
}

#[cfg(test)]
#[path = "mt_gate_tests.rs"]
mod tests;
