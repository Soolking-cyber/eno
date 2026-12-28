//! `src/lib/meta-description.ts`; unit `shared:lib#30`, note `shared-lib-30.md`.
//!
//! Titles and descriptions as long as a search result shows them. ⛔ Characters and pixels both: capitals, "Đ" and "—" are wide, so a
//! text within its number of characters can still be cut. Lengths are UTF-16 units, as in TypeScript.

use js_compat::text::{is_space, to_lower_case, trim_start, utf16_len, utf16_slice};

use crate::serp_width::{DESCRIPTION_MAX_PX, TITLE_MAX_PX, description_px, title_px};

/// The usual `max` of a title, in characters.
pub const TITLE_MAX: usize = 60;
/// The usual `max` of [`title_with_site`].
pub const TITLE_WITH_SITE_MAX: usize = 70;
/// The usual `max` of a description.
pub const DESCRIPTION_MAX: usize = 155;
/// The usual `min` of [`fill_description`]: below it Bing calls a description too short.
pub const DESCRIPTION_MIN: usize = 120;

/// The page's own words first, then the given facts in their order until the text has `min` characters. A fact that would pass `max` is
/// left out whole; only a lead that is itself too long is cut, at a word.
#[must_use]
pub fn fill_description(lead: &str, extras: &[Option<&str>], min: usize, max: usize) -> String {
    let mut text = one_line(lead);
    for extra in extras {
        if utf16_len(&text) >= min {
            break;
        }
        let extra = one_line(extra.unwrap_or_default());
        if extra.is_empty() {
            continue;
        }
        if text.is_empty() {
            text = extra;
            continue;
        }
        let joint = if text.ends_with(['.', '!', '?', '…', ':']) {
            " "
        } else {
            ". "
        };
        let next = format!("{text}{joint}{extra}");
        if fits_description(&next, max) {
            text = next;
        }
    }
    clip_description(&text, max)
}

/// `s.replace(/\s+/g, ' ').trim()`
fn one_line(s: &str) -> String {
    let words: Vec<&str> = s.split(is_space).filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

#[must_use]
pub fn fits_title(s: &str, max: usize) -> bool {
    utf16_len(s) <= max && title_px(s) <= TITLE_MAX_PX
}

#[must_use]
pub fn fits_description(s: &str, max: usize) -> bool {
    utf16_len(s) <= max && description_px(s) <= DESCRIPTION_MAX_PX
}

/// Cut to `max` characters, then a word at a time shorter until it is narrow enough. Below 13 characters it stays as it is.
fn clip_to_width(s: &str, max: usize, width: fn(&str) -> f64, max_px: f64) -> String {
    let mut out = clip(s, max);
    let mut most = max.min(utf16_len(&out));
    while width(&out) > max_px && most > 12 {
        out = clip(s, most);
        most -= 1;
    }
    out
}

/// A title cut at a word to `max` characters and to `max_px`, usually [`TITLE_MAX_PX`].
#[must_use]
pub fn clip_title(s: &str, max: usize, max_px: f64) -> String {
    clip_to_width(s, max, title_px, max_px)
}

/// A description cut at a word to `max` characters and the width of a result.
#[must_use]
pub fn clip_description(s: &str, max: usize) -> String {
    clip_to_width(s, max, description_px, DESCRIPTION_MAX_PX)
}

/// Words that end in a stop without ending a sentence.
const NOT_AN_END: [&str; 15] = [
    "tp", "q", "p", "tx", "st", "mr", "mrs", "ms", "dr", "no", "vs", "e.g", "i.e", "etc", "approx",
];

/// Whether the ".", "!" or "?" at byte `at` ends a sentence: a space and a capital, a digit or an opening mark follow (or nothing), and it
/// does not belong to an abbreviation or a single letter ("TP. Hồ Chí Minh", "Q. 1", "2.5").
fn ends_sentence(s: &str, at: usize) -> bool {
    let rest = &s[at + 1..];
    if !rest.is_empty() {
        if !rest.starts_with(is_space) {
            return false;
        }
        if let Some(next) = trim_start(rest).chars().next() {
            let opens = next.is_ascii_digit() || matches!(next, '"' | '“' | '(');
            // TypeScript looks at one UTF-16 unit, and half of a character has no case.
            let capital = next.len_utf16() == 1
                && to_lower_case(next.encode_utf8(&mut [0; 4])) != next.to_string();
            if !opens && !capital {
                return false;
            }
        }
    }
    if !s[at..].starts_with('.') {
        return true;
    }
    let before = &s[..at];
    let word = &before[before.rfind(' ').map_or(0, |space| space + 1)..];
    let word = to_lower_case(word);
    let word = word.trim_start_matches(['(', '"', '“', '‘', '\'', '[']);
    utf16_len(word) > 1 && !NOT_AN_END.contains(&word)
}

/// A description that fits, cut after a sentence where that leaves [`DESCRIPTION_MIN`] characters, otherwise at a word.
#[must_use]
pub fn sentence_description(s: &str, max: usize) -> String {
    if fits_description(s, max) {
        return s.to_owned();
    }
    let mut best = "";
    for (at, _) in s.match_indices(['.', '!', '?']) {
        if !ends_sentence(s, at) {
            continue;
        }
        let cut = &s[..=at];
        if !fits_description(cut, max) {
            break;
        }
        best = cut;
    }
    if utf16_len(best) >= DESCRIPTION_MIN {
        best.to_owned()
    } else {
        clip_description(s, max)
    }
}

/// At most `max` characters, cut at the last word boundary and closed with "…".
fn clip(s: &str, max: usize) -> String {
    if utf16_len(s) <= max {
        return s.to_owned();
    }
    let end = isize::try_from(max).unwrap_or(isize::MAX) - 1;
    let cut = utf16_slice(s, 0, Some(end));
    let kept = match cut.rfind(' ') {
        Some(space) if utf16_len(&cut[..space]) as f64 > max as f64 * 0.6 => &cut[..space],
        _ => cut.as_str(),
    };
    let kept = kept.trim_end_matches(|c| {
        is_space(c) || matches!(c, ',' | ';' | ':' | '·' | '|' | '—' | '–' | '-')
    });
    format!("{kept}…")
}

/// `<title> | <site>` while that fits, otherwise the title alone, itself cut if it is too long.
#[must_use]
pub fn title_with_site(title: &str, site_name: &str, max: usize) -> String {
    let full = format!("{title} | {site_name}");
    if fits_title(&full, max) {
        full
    } else {
        clip_title(title, max, TITLE_MAX_PX)
    }
}

/// A listing's title: `<title> — <price> | <site>`. An official partner's listing names its `shop` in place of the site, but only where the
/// title fits whole beside it. The site goes first, then the title is cut at a word. ⛔ The price is never cut: one too long to share the
/// line is dropped.
#[must_use]
pub fn title_with_price(
    title: &str,
    price: &str,
    site_name: &str,
    max: usize,
    shop: Option<&str>,
) -> String {
    let tail = if price.is_empty() {
        String::new()
    } else {
        format!(" — {price}")
    };
    let shop = one_line(shop.unwrap_or_default());
    let whole = format!("{title}{tail}");
    let with_shop = (!shop.is_empty()).then(|| format!("{whole} · {shop}"));
    let candidates = [
        with_shop,
        Some(format!("{whole} | {site_name}")),
        Some(whole),
    ];
    for candidate in candidates.into_iter().flatten() {
        if fits_title(&candidate, max) {
            return candidate;
        }
    }
    let room = max.saturating_sub(utf16_len(&tail)).max(24);
    let room_px = (TITLE_MAX_PX - title_px(&tail)).max(200.0);
    let shared = format!("{}{tail}", clip_title(title, room, room_px));
    if fits_title(&shared, max) {
        shared
    } else {
        title_with_site(title, site_name, max)
    }
}

/// A shop's title: `<name> — listings on <site>`, for a long name as [`title_with_site`].
#[must_use]
pub fn shop_title(name: &str, site_name: &str, lang: Option<&str>, max: usize) -> String {
    let phrase = if lang == Some("vi") {
        "tin đăng trên"
    } else {
        "listings on"
    };
    let full = format!("{name} — {phrase} {site_name}");
    if fits_title(&full, max) {
        full
    } else {
        title_with_site(name, site_name, max)
    }
}

/// The first that fits, longest first, else the last; `None` only without any.
#[must_use]
pub fn first_that_fits<S: AsRef<str>>(candidates: &[S], max: usize) -> Option<&str> {
    candidates
        .iter()
        .map(AsRef::as_ref)
        .find(|candidate| fits_title(candidate, max))
        .or_else(|| candidates.last().map(AsRef::as_ref))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// What `oracle/description.ts` recorded: name, arguments, answer.
    const RECORDED: &str = include_str!("../tests/fixtures/shared-lib-30-description.json");

    fn answer(name: &str, a: &[Value]) -> Value {
        let text = |i: usize| a[i].as_str().unwrap_or_default();
        let size = |i: usize| usize::try_from(a[i].as_u64().unwrap()).unwrap();
        match name {
            "fillDescription" => {
                let extras: Vec<Option<&str>> =
                    a[1].as_array().unwrap().iter().map(Value::as_str).collect();
                json!(fill_description(text(0), &extras, size(2), size(3)))
            }
            "fitsTitle" => json!(fits_title(text(0), size(1))),
            "fitsDescription" => json!(fits_description(text(0), size(1))),
            "clip" => json!(clip(text(0), size(1))),
            "clipTitle" => json!(clip_title(text(0), size(1), a[2].as_f64().unwrap())),
            "clipDescription" => json!(clip_description(text(0), size(1))),
            "sentenceDescription" => json!(sentence_description(text(0), size(1))),
            "titleWithSite" => json!(title_with_site(text(0), text(1), size(2))),
            "titleWithPrice" => json!(title_with_price(
                text(0),
                text(1),
                text(2),
                size(3),
                a[4].as_str()
            )),
            "shopTitle" => json!(shop_title(text(0), text(1), a[2].as_str(), size(3))),
            "firstThatFits" => {
                let all: Vec<&str> = a[0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .flat_map(Value::as_str)
                    .collect();
                json!(first_that_fits(&all, size(1)))
            }
            other => unreachable!("{other}"),
        }
    }

    fn compare(only: impl Fn(&str) -> bool) {
        let cases: Vec<(String, Vec<Value>, Value)> = serde_json::from_str(RECORDED).unwrap();
        let mut seen = 0;
        for (name, a, expected) in cases.iter().filter(|(name, ..)| only(name)) {
            assert_eq!(answer(name, a), *expected, "{name} {a:?}");
            seen += 1;
        }
        assert!(seen > 10);
    }

    #[test]
    fn a_text_is_cut_at_a_word_as_in_typescript() {
        compare(|name| name == "clip");
    }

    #[test]
    fn every_function_answers_as_typescript() {
        compare(|_| true);
    }

    #[test]
    fn a_stop_after_an_abbreviation_ends_no_sentence() {
        for (text, ends) in [
            ("Go now.", true),
            ("Go now. Then", true),
            ("Go now. then", false),
            ("Go now.Then", false),
            ("Go now. (then", true),
            ("ở TP. Hồ Chí Minh", false),
            ("ở (TP. Hồ Chí Minh", false),
            ("ở Q. 1", false),
            ("e.g. This", false),
            ("Really! Then", true),
            ("Go now. 🛵", false),
            (". Then", false),
        ] {
            let at = text.rfind(['.', '!']).unwrap();
            assert_eq!(ends_sentence(text, at), ends, "{text}");
        }
    }
}
