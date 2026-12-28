//! `src/lib/guides/edition.ts`; unit `shared:lib/guides#1`, note `shared-lib_guides-1.md`.
//!
//! The patterns are not typed here: `rust/contract/guides-edition.json` is exported from the TypeScript, and `regress` runs
//! them with the flags they have there.

use regress::Regex;
use serde::Deserialize;
use serde_json::Value;
use std::{borrow::Cow, sync::LazyLock};

pub const EXCEPTION_SLUG: &str = "evisa-saigon-work-permit-and-trc-ho-chi-minh-city";

/// `visible`: what a reader sees. Characters nobody sees go, then bold markers, then a link's address.
const UNSEEN: &str = r"\p{Cf}";
const LINK: &str = r"\[([^\]]*)\]\([^)]*\)";
/// A text that holds one of these gets no exception.
const BIDI: &str = r"[\u202A-\u202E\u2066-\u2069]";

#[derive(Deserialize)]
struct Pattern {
    source: String,
    flags: String,
}

#[derive(Deserialize)]
struct Exported {
    banned: Pattern,
    exceptions: Vec<(String, Vec<Pattern>)>,
}

impl Pattern {
    fn compile(&self) -> Option<Regex> {
        Regex::with_flags(&self.source, self.flags.as_str()).ok()
    }
}

struct Rules {
    banned: Regex,
    exceptions: Vec<(String, Vec<Regex>)>,
    unseen: Regex,
    link: Regex,
    bidi: Regex,
}

/// `None` only if the exported file or a pattern does not load (a test says they do); every text is then refused.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    let exported: Exported =
        serde_json::from_str(include_str!("../../../contract/guides-edition.json")).ok()?;
    let mut exceptions = Vec::new();
    for (slug, patterns) in &exported.exceptions {
        let compiled = patterns
            .iter()
            .map(Pattern::compile)
            .collect::<Option<_>>()?;
        exceptions.push((slug.clone(), compiled));
    }
    Some(Rules {
        banned: exported.banned.compile()?,
        exceptions,
        unseen: Regex::with_flags(UNSEEN, "u").ok()?,
        link: Regex::new(LINK).ok()?,
        bidi: Regex::with_flags(BIDI, "u").ok()?,
    })
});

impl Rules {
    fn allowed(&self, slug: &str) -> Option<&[Regex]> {
        let found = self.exceptions.iter().find(|(key, _)| key == slug);
        found.map(|(_, patterns)| patterns.as_slice())
    }

    fn visible(&self, raw: &str) -> String {
        let seen = replaced(&self.unseen, raw, |_| None, "").replace("**", "");
        replaced(&self.link, &seen, |found| found.group(1), "")
    }
}

/// `text.replace(re /g, (m, group1) => (group1 ?? '') + after)`. No pattern here can match nothing.
fn replaced(
    re: &Regex,
    text: &str,
    keep: impl Fn(&regress::Match) -> Option<regress::Range>,
    after: &str,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for found in re.find_iter(text) {
        out.push_str(&text[last..found.start()]);
        if let Some(group) = keep(&found) {
            out.push_str(&text[group]);
        }
        out.push_str(after);
        last = found.end();
    }
    out.push_str(&text[last..]);
    out
}

/// The text the banned pattern is run on. It has no `u` flag, and JavaScript then never folds a non-ASCII letter to an ASCII
/// one; `regress` takes `ſ` for `s`. Such letters are swapped for a character of the same length that the pattern does not
/// name, so a match keeps its place. `ı` and the Kelvin sign are the other two that case mapping turns into ASCII.
fn searched(s: &str) -> Cow<'_, str> {
    if !s.contains(['ſ', 'ı', '\u{212a}']) {
        return Cow::Borrowed(s);
    }
    Cow::Owned(s.replace(['ſ', 'ı'], "¤").replace('\u{212a}', "☃"))
}

/// `GUIDE_EXCEPTIONS.has(slug)`.
pub fn has_edition_exception(slug: &str) -> bool {
    RULES.as_ref().is_some_and(|r| r.allowed(slug).is_some())
}

/// `GUIDE_BANNED`. Its callers must refuse the text when this is `None`, and give it no `ſ`, `ı` or Kelvin sign unswapped
/// (see `banned_word_in_str`, which does both).
pub fn guide_banned() -> Option<&'static Regex> {
    RULES.as_ref().map(|r| &r.banned)
}

/// `blankException`: the phrases its guide's exception allows, blanked; any other slug's text comes back as it was.
pub fn blank_exception<'a>(text: &'a str, slug: Option<&str>) -> Cow<'a, str> {
    let Some(rules) = RULES.as_ref() else {
        return Cow::Borrowed(text);
    };
    let Some(allowed) = slug.and_then(|slug| rules.allowed(slug)) else {
        return Cow::Borrowed(text);
    };
    let seen = js_compat::text::nfkc(text);
    if rules.bidi.find(&seen).is_some() {
        return Cow::Owned(seen);
    }
    let blanked = allowed
        .iter()
        .fold(seen, |t, re| replaced(re, &t, |found| found.group(1), " "));
    Cow::Owned(blanked)
}

/// `bannedWordIn`: the first banned word anywhere in this value, one string at a time. Object keys are not read.
pub fn banned_word_in(value: &Value, slug: Option<&str>) -> Option<String> {
    match value {
        Value::String(s) => banned_word_in_str(s, slug),
        Value::Array(items) => items.iter().find_map(|v| banned_word_in(v, slug)),
        Value::Object(map) => map.values().find_map(|v| banned_word_in(v, slug)),
        Value::Null | Value::Bool(_) | Value::Number(_) => None,
    }
}

/// `bannedWordIn` of one string: as printed and as written, each also with its hyphens read as spaces.
pub fn banned_word_in_str(s: &str, slug: Option<&str>) -> Option<String> {
    let Some(rules) = RULES.as_ref() else {
        return Some(String::new());
    };
    let raw = js_compat::text::nfc(s);
    let visible = rules.visible(&raw);
    for text in [visible.as_str(), raw.as_str()] {
        for form in [Cow::Borrowed(text), Cow::Owned(spaced(text))] {
            let read = blank_exception(&form, slug);
            if let Some(hit) = rules.banned.find(&searched(&read)) {
                return Some(read[hit.range()].to_owned());
            }
        }
    }
    None
}

/// `text.replace(/[-_]+/g, ' ')`.
fn spaced(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = false;
    for c in text.chars() {
        let dash = c == '-' || c == '_';
        if !dash {
            out.push(c);
        } else if !run {
            out.push(' ');
        }
        run = dash;
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Recorded from the TypeScript by `w/shared-lib_guides-1/oracle/edition.ts`: `[slug, input, bannedWordIn, blankException]`,
    /// the last `null` when the text comes back unchanged.
    const CASES: &str = include_str!("../tests/fixtures/shared-lib_guides-1-edition.jsonl");

    #[test]
    fn rules_load() {
        assert!(RULES.is_some());
        assert!(guide_banned().is_some());
        assert!(has_edition_exception(EXCEPTION_SLUG));
        for other in ["constructor", "evisa-saigon", "a-guide", ""] {
            assert!(!has_edition_exception(other), "{other}");
        }
    }

    fn compare(recording: &str) -> (usize, Vec<String>) {
        let mut wrong = Vec::new();
        let mut count = 0;
        for line in recording.lines() {
            let (slug, input, banned, blanked): (
                Option<String>,
                Value,
                Option<String>,
                Option<String>,
            ) = serde_json::from_str(line).unwrap();
            count += 1;
            let got = banned_word_in(&input, slug.as_deref());
            if got != banned {
                wrong.push(format!("banned {slug:?} {input}: {got:?} != {banned:?}"));
            }
            if let Value::String(s) = &input {
                let got = blank_exception(s, slug.as_deref());
                let expected = blanked.as_deref().unwrap_or(s);
                if got != expected {
                    wrong.push(format!("blank {slug:?} {input}: {got:?} != {expected:?}"));
                }
            }
        }
        (count, wrong)
    }

    #[test]
    fn every_recorded_text_reads_as_in_typescript() {
        let (count, wrong) = compare(CASES);
        assert!(count > 500, "{count}");
        assert!(
            wrong.is_empty(),
            "{} of {count}: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(20)]
        );
    }

    /// Random joins and every string of every guide: the gunzipped `oracle/full/edition.jsonl.gz`.
    #[test]
    #[ignore = "needs the full recording in GUIDES_EDITION_RECORDING"]
    fn full_recording_reads_as_in_typescript() {
        let path = std::env::var("GUIDES_EDITION_RECORDING").unwrap();
        let recording = std::fs::read_to_string(path).unwrap();
        let lines: Vec<&str> = recording.lines().collect();
        // A quarter of an hour on one core in a debug build.
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let parts: Vec<(usize, Vec<String>)> = std::thread::scope(|scope| {
            let running: Vec<_> = lines
                .chunks(lines.len().div_ceil(cores).max(1))
                .map(|part| scope.spawn(move || compare(&part.join("\n"))))
                .collect();
            running.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let count: usize = parts.iter().map(|part| part.0).sum();
        let wrong: Vec<String> = parts.into_iter().flat_map(|part| part.1).collect();
        assert!(count > 200_000, "{count}");
        assert!(
            wrong.is_empty(),
            "{} of {count}: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(20)]
        );
    }

    #[test]
    fn integer_keys_are_read_first() {
        let value = js_compat::json::parse(r#"{"b":"PayPal","2":"visa"}"#).unwrap();
        assert_eq!(banned_word_in(&value, None).as_deref(), Some("visa"));
        assert_eq!(
            banned_word_in(&json!({"visa": "ok", "n": 1, "z": null}), None),
            None
        );
    }

    /// Which code points each part of the patterns takes, over all of Unicode, against the lists JavaScript gave.
    #[test]
    fn character_sets_are_javascripts() {
        let sets: Vec<(String, String, Vec<(u32, u32)>)> = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_guides-1-sets.json"
        ))
        .unwrap();
        for (source, flags, expected) in sets {
            let re = Regex::with_flags(&source, flags.as_str()).unwrap();
            let mut got: Vec<(u32, u32)> = Vec::new();
            let mut text = String::new();
            for c in '\0'..=char::MAX {
                text.clear();
                text.push(c);
                let swapped = if flags.contains('u') {
                    Cow::Borrowed(text.as_str())
                } else {
                    searched(&text)
                };
                if re.find(&swapped).is_some() {
                    match got.last_mut() {
                        Some(last) if last.1 + 1 == u32::from(c) => last.1 += 1,
                        _ => got.push((c.into(), c.into())),
                    }
                }
            }
            assert_eq!(got, expected, "/{source}/{flags}");
        }
    }
}
