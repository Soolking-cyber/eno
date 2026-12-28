//! `src/lib/city-short.ts`; unit `shared:lib#8`, note `shared-lib-8.md`.
//!
//! Place names for a narrow line, and their English spelling without a translator. The patterns of TypeScript are read by hand here, so
//! that no text costs more than its length; only Unicode's classes come from `regress`.

use std::sync::LazyLock;

use js_compat::text::{is_space, nfc, nfd, to_lower_case, trim, trim_end, trim_start};
use regress::Regex;

/// `^[\p{L}\p{N}]$` and `^\p{Lu}\p{L}*$`. `None` only if one does not compile, and a test says they do.
static CLASSES: LazyLock<Option<(Regex, Regex)>> = LazyLock::new(|| {
    let u = |source| Regex::with_flags(source, "u").ok();
    Some((u(r"^[\p{L}\p{N}]$")?, u(r"^\p{Lu}\p{L}*$")?))
});

fn is_letter_or_number(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric();
    }
    let mut buffer = [0; 4];
    CLASSES
        .as_ref()
        .is_some_and(|(letter, _)| letter.find(c.encode_utf8(&mut buffer)).is_some())
}

fn is_capitalised(word: &str) -> bool {
    CLASSES
        .as_ref()
        .is_some_and(|(_, capitalised)| capitalised.find(word).is_some())
}

/// `replace(/\s+/g, ' ')`
fn one_space(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        let space = is_space(c);
        if !space {
            out.push(c);
        } else if !in_space {
            out.push(' ');
        }
        in_space = space;
    }
    out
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

fn fold(s: &str) -> String {
    let plain = to_lower_case(&unaccent(s)).replace(['.', ','], " ");
    trim(&one_space(&plain)).to_owned()
}

/// Whether a folded name is `city`, with or without "thành phố" before it.
fn names_city(folded: &str, cities: &[&str]) -> bool {
    let bare = ["thanh pho ", "tp "]
        .iter()
        .find_map(|prefix| folded.strip_prefix(prefix))
        .unwrap_or(folded);
    cities.contains(&bare)
}

/// Whether the whole location is Ho Chi Minh City. A district of it is not.
#[must_use]
pub fn is_hcmc(location: Option<&str>) -> bool {
    location.is_some_and(|l| names_city(&fold(l), &["ho chi minh", "ho chi minh city"]))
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

/// `\s(?:Ward|Commune)$`: the place of that white space.
fn ward_at_end(s: &str) -> Option<usize> {
    let (at, space) = s.char_indices().rev().find(|&(_, c)| is_space(c))?;
    let word = &s[at + space.len_utf8()..];
    (word.eq_ignore_ascii_case("ward") || word.eq_ignore_ascii_case("commune")).then_some(at)
}

const OPENING: [char; 2] = ['(', '（'];
const CLOSING: [char; 2] = [')', '）'];

/// The shortest useful form of a location for a card: no bracket that names a ward, and no Ho Chi Minh City at the end.
#[must_use]
pub fn card_area(text: &str) -> String {
    let mut bare = String::with_capacity(text.len());
    // No bracket of a ward reaches over a comma or a closing bracket.
    for part in text.split_inclusive([')', '）', ',']) {
        let inner = part.strip_suffix(CLOSING);
        let ward = inner.and_then(|inner| {
            let space = ward_at_end(inner);
            inner.match_indices(OPENING).find_map(|(at, bracket)| {
                let from = at + bracket.len();
                let names_ward =
                    starts_with_ward(&inner[from..]) || space.is_some_and(|space| from <= space);
                names_ward.then_some(at)
            })
        });
        match ward {
            Some(at) => {
                bare.push_str(&part[..at]);
                bare.push(' ');
            }
            None => bare.push_str(part),
        }
    }
    let bare = one_space(&bare);
    let mut parts = comma_parts(trim(&bare));
    if parts.len() > 1 && is_hcmc(parts.last().copied()) {
        parts.pop();
    }
    let area = parts.join(", ");
    if area.is_empty() {
        text.to_owned()
    } else {
        area
    }
}

/// The English spelling for a card: "Quận Bình Thạnh" is "Binh Thanh District".
#[must_use]
pub fn card_area_en(text: &str) -> String {
    comma_parts(&nfc(text))
        .into_iter()
        .map(area_segment_en)
        .collect::<Vec<_>>()
        .join(", ")
}

/// `.` of a pattern stops at these.
fn has_line_end(s: &str) -> bool {
    s.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
}

fn area_segment_en(segment: &str) -> String {
    let t = trim(segment);
    let level = [
        ("quận", "District"),
        ("huyện", "District"),
        ("phường", "Ward"),
        ("xã", "Commune"),
        ("thị trấn", "Town"),
        ("tp", "City"),
        ("thành phố", "City"),
    ]
    .into_iter()
    .find_map(|(level, label)| Some((level, label, after_word(t, level)?)));
    let Some((level, label, mut name)) = level else {
        return unaccent(t);
    };
    if level == "tp" {
        // "TP." alone keeps its dot as the name.
        name = name
            .strip_prefix('.')
            .filter(|rest| !rest.is_empty())
            .unwrap_or(name);
    }
    let name = trim_start(name);
    if name.is_empty() || has_line_end(name) {
        return unaccent(t);
    }
    if name.bytes().all(|b| b.is_ascii_digit()) {
        format!("{label} {name}")
    } else {
        format!("{} {label}", unaccent(name))
    }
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

/// What stands in the first bracket that is closed, not empty and has no bracket inside.
fn first_bracket(s: &str) -> Option<&str> {
    let mut opened = None;
    for (at, bracket) in s.match_indices(BRACKETS) {
        if bracket.starts_with(OPENING) {
            opened = Some(at + bracket.len());
        } else if let Some(from) = opened.take()
            && from < at
        {
            return Some(&s[from..at]);
        }
    }
    None
}

/// Whether one of the texts already names the place in the location's bracket, in Vietnamese or in English.
#[must_use]
pub fn bracket_named_in(location: &str, texts: &[Option<&str>]) -> bool {
    let location = nfc(location);
    let Some(inner) = first_bracket(&location).map(trim).filter(|i| !i.is_empty()) else {
        return false;
    };
    let english = admin_level_en(inner);
    texts.iter().flatten().any(|text| {
        place_named_in(text, inner) || english.as_ref().is_some_and(|en| place_named_in(text, en))
    })
}

/// Whether the text names the place as whole words, without regard to accents and case.
#[must_use]
pub fn place_named_in(text: &str, place: &str) -> bool {
    let fold = |s: &str| trim(&to_lower_case(&unaccent(s))).to_owned();
    let (text, place) = (fold(text), fold(place));
    !place.is_empty()
        && matches(&text, &place).any(|at| {
            let before = text[..at].chars().next_back();
            let after = text[at + place.len()..].chars().next();
            !before.is_some_and(is_letter_or_number) && !after.is_some_and(is_letter_or_number)
        })
}

/// Where `word` stands in the text, matches that overlap included. `str::find` from each match on would start over with a long word
/// that repeats itself; this (Knuth, Morris, Pratt) reads the text once. `word` is not empty.
fn matches(text: &str, word: &str) -> impl Iterator<Item = usize> {
    let word = word.as_bytes();
    // For each start of `word`: how much of its end is a start of `word` again.
    let mut again = vec![0; word.len()];
    let mut same = 0;
    for at in 1..word.len() {
        same = longer(word, &again, same, word[at]);
        again[at] = same;
    }
    let mut same = 0;
    text.bytes().enumerate().filter_map(move |(at, byte)| {
        same = longer(word, &again, same, byte);
        (same == word.len()).then(|| at + 1 - same)
    })
}

/// How much of `word` the text ends with after one more byte, when it was `same` before.
fn longer(word: &[u8], again: &[usize], mut same: usize, byte: u8) -> usize {
    while same > 0 && word.get(same) != Some(&byte) {
        same = again[same - 1];
    }
    same + usize::from(word.get(same) == Some(&byte))
}

/// The English of a job's place: "Ho Chi Minh City" and "Hanoi" as people write them, other names without accents.
#[must_use]
pub fn job_place_en(place: &str) -> String {
    if is_hcmc(Some(place)) {
        "Ho Chi Minh City".to_owned()
    } else if names_city(&fold(place), &["ha noi", "hanoi"]) {
        "Hanoi".to_owned()
    } else {
        admin_place_en(Some(place)).unwrap_or_else(|| unaccent(place))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use serde_json::Value;

    use super::*;

    /// Every recorded answer of one TypeScript function (`w/shared-lib-8/oracle/gen.ts`): a line is `[function, [arguments], answer]`.
    pub(crate) fn cases(function: &str, ours: impl Fn(&[Value]) -> Value) {
        let mut seen = 0;
        let mut wrong = Vec::new();
        let recorded = concat!(
            include_str!("../tests/fixtures/shared-lib-8-places.jsonl"),
            include_str!("../tests/fixtures/shared-lib-8-consent.jsonl")
        );
        for line in recorded.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            if case[0] != function {
                continue;
            }
            seen += 1;
            let got = ours(case[1].as_array().unwrap());
            if got != case[2] {
                wrong.push(format!("{line}\n  got {got}"));
            }
        }
        eprintln!("{function}: {seen} cases");
        assert!(seen > 0, "no case of {function}");
        assert!(
            wrong.is_empty(),
            "{function}: {} of {seen} differ\n{}",
            wrong.len(),
            wrong[..wrong.len().min(8)].join("\n")
        );
    }

    #[test]
    fn answers_as_typescript() {
        assert!(CLASSES.is_some());
        let text = |v: &Value| v.as_str().unwrap().to_owned();
        cases("isHcmc", |a| is_hcmc(a[0].as_str()).into());
        cases("cardArea", |a| card_area(&text(&a[0])).into());
        cases("cardAreaEn", |a| card_area_en(&text(&a[0])).into());
        cases("adminPlaceEn", |a| admin_place_en(a[0].as_str()).into());
        cases("bracketNamedIn", |a| {
            let texts: Vec<_> = a[1].as_array().unwrap().iter().map(Value::as_str).collect();
            bracket_named_in(&text(&a[0]), &texts).into()
        });
        cases("placeNamedIn", |a| {
            place_named_in(&text(&a[0]), &text(&a[1])).into()
        });
        cases("jobPlaceEn", |a| job_place_en(&text(&a[0])).into());
    }

    #[test]
    fn hostile_text_ends_soon() {
        for piece in [" ", "(", ",", "( ", " ,", "(Phường ", "Quận ", "a", "()"] {
            let long = piece.repeat(200_000 / piece.len());
            let started = std::time::Instant::now();
            let _ = card_area(&long);
            let _ = card_area_en(&long);
            let _ = admin_place_en(Some(&long));
            let _ = bracket_named_in(&long, &[Some(&long)]);
            let _ = job_place_en(&long);
            let took = started.elapsed();
            assert!(took.as_secs() < 10, "{piece:?}: {took:?}");
        }
    }

    #[test]
    fn every_match_is_found() {
        let parts = ["a", "b", "é", "ab", "aé", " "];
        let mut seed = 8_usize;
        let mut some = |most: usize| -> String {
            let mut next = || {
                seed = (seed * 1_103_515_245 + 12_345) % (1 << 31);
                seed >> 16
            };
            (0..=next() % most).map(|_| parts[next() % 6]).collect()
        };
        for _ in 0..20_000 {
            let (text, word) = (some(24), some(4));
            let wanted: Vec<usize> = text
                .char_indices()
                .map(|(at, _)| at)
                .filter(|&at| text[at..].starts_with(&word))
                .collect();
            let found: Vec<usize> = matches(&text, &word).collect();
            assert_eq!(found, wanted, "{word:?} in {text:?}");
        }
    }

    /// A long name that almost repeats itself: every letter of the text begins a match.
    #[test]
    fn a_long_name_is_searched_once() {
        let (text, name) = ("a".repeat(80_000), "a".repeat(40_000));
        let started = std::time::Instant::now();
        assert!(!place_named_in(&text, &name));
        assert!(place_named_in(&format!("{text} {name}"), &name));
        assert!(!bracket_named_in(&format!("({name})"), &[Some(&text)]));
        let took = started.elapsed();
        assert!(took.as_secs() < 2, "{took:?}");
    }
}
