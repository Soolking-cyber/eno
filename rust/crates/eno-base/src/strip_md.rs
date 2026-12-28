//! `src/lib/strip-md.ts`; unit `shared:lib#55`, note `shared-lib-55.md`.
//!
//! The steps are the patterns of the TypeScript in its order, written out: every step takes time in proportion to the text, and a length
//! counts UTF-16 units as JavaScript does.

#![warn(unused, clippy::all, clippy::todo)]

use std::borrow::Cow;

use js_compat::text::{is_space, trim, trim_start, utf16_len};

const BLANK: [char; 2] = [' ', '\t'];

/// Markdown marks out, words in. `- ` lists stay and every other bullet becomes one. A single `*` is taken for emphasis only around whole
/// words: "10*20*30cm" is a size.
#[must_use]
pub fn strip_markdown(s: &str) -> String {
    let mut s = unix_lines(s);
    // Every step writes the text anew and few texts have many kinds of marks, so a step runs only on a text with its mark.
    let has = |s: &str, mark: u8| s.as_bytes().contains(&mark);
    if has(&s, b'*') {
        s = each_line_start(&s, "- ", |rest| rest.strip_prefix('*')).into();
    }
    // The first byte of each of these; other signs have it too.
    if has(&s, 0xe2) {
        s = each_line_start(&s, "- ", |rest| rest.strip_prefix(['•', '‣', '▪', '–'])).into();
    }
    if has(&s, b'#') {
        s = each_line_start(&s, "", |rest| {
            let after = rest.trim_start_matches('#');
            (1..=6)
                .contains(&(rest.len() - after.len()))
                .then_some(after)
        })
        .into();
    }
    if has(&s, b'*') {
        s = unwrap(&unwrap(&s, "***", '*'), "**", '*').into();
    }
    if has(&s, b'_') {
        s = unwrap(&s, "__", '_').into();
    }
    if has(&s, b'*') {
        s = emphasis(&s).into();
    }
    if has(&s, b'`') {
        s = unwrap(&fences(&s), "`", '`').into();
    }
    if has(&s, b'[') {
        s = links(&s).into();
    }
    // A line end begins with one of these bytes. Blanks at the end of the text go with `trim`.
    let mut pairs = s.as_bytes().windows(2);
    if pairs.any(|pair| matches!(pair, [b' ' | b'\t', b'\n' | b'\r' | 0xe2])) {
        s = line_ends(&s).into();
    }
    if s.contains("\n\n\n") {
        s = blank_lines(&s).into();
    }
    trim(&s).to_owned()
}

/// A rich description as one line of prose, for places that print it as it is. A heading becomes "Heading:", a bullet or a line a
/// sentence.
#[must_use]
pub fn plain_snippet(s: &str) -> String {
    plain_snippet_within(s, usize::MAX)
}

/// [`plain_snippet`] for a caller that keeps `max` UTF-16 units of it: lines after these are not read. What it gives may be longer.
#[must_use]
pub fn plain_snippet_within(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut units = 0;
    for line in unix_lines(s).split('\n') {
        let line = match heading(line) {
            Some(words) => strip_markdown(&format!("{words}:")),
            None => strip_markdown(line),
        };
        // `^\s*-\s+`
        let line = match trim_start(&line).strip_prefix('-') {
            Some(rest) if rest.starts_with(is_space) => trim(rest),
            _ => trim(&line),
        };
        if line.is_empty() {
            continue;
        }
        let start = out.len();
        if start > 0 {
            let ended = out.ends_with([':', '.', '!', '?', ';', ',', ')', ']']);
            out.push_str(if ended { " " } else { ". " });
        }
        for (at, word) in line.split(is_space).filter(|w| !w.is_empty()).enumerate() {
            if at > 0 {
                out.push(' ');
            }
            out.push_str(word);
        }
        units += utf16_len(&out[start..]);
        if units >= max {
            break;
        }
    }
    out
}

/// `\r\n?` to `\n`
fn unix_lines(s: &str) -> Cow<'_, str> {
    if s.contains('\r') {
        s.replace("\r\n", "\n").replace('\r', "\n").into()
    } else {
        s.into()
    }
}

/// Where `^` and `$` of a pattern with the flag m stand.
fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `^[ \t]*<mark>[ \t]+` to `with`. `mark` gives what follows it.
fn each_line_start(s: &str, with: &str, mark: impl Fn(&str) -> Option<&str>) -> String {
    let mut out = String::with_capacity(s.len());
    for line in s.split_inclusive(is_line_end) {
        let rest = mark(line.trim_start_matches(BLANK)).filter(|rest| rest.starts_with(BLANK));
        match rest {
            Some(rest) => {
                out.push_str(with);
                out.push_str(rest.trim_start_matches(BLANK));
            }
            None => out.push_str(line),
        }
    }
    out
}

/// `<mark>([^<c>\n]+)<mark>` to `$1`, where `mark` is made of `c`.
fn unwrap(s: &str, mark: &str, c: char) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find(mark) {
        let after = &rest[at + mark.len()..];
        let end = after.find([c, '\n']).unwrap_or(after.len());
        match after[end..].strip_prefix(mark).filter(|_| end > 0) {
            Some(next) => {
                out.push_str(&rest[..at]);
                out.push_str(&after[..end]);
                rest = next;
            }
            None => {
                // A mark is ASCII.
                out.push_str(&rest[..=at]);
                rest = &rest[at + 1..];
            }
        }
    }
    out + rest
}

/// `(^|\s)\*([^*\n]{1,120}?)\*(?=[\s.,!?;:)]|$)` to `$1$2`
fn emphasis(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    let mut before = None;
    while let Some(at) = rest.find('*') {
        let last = rest[..at].chars().next_back().or(before);
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let words = last
            .is_none_or(is_space)
            .then(|| emphasised(after))
            .flatten();
        match words {
            Some(words) => {
                out.push_str(words);
                rest = &after[words.len() + 1..];
            }
            None => {
                out.push('*');
                rest = after;
            }
        }
        before = Some('*');
    }
    out + rest
}

/// The words up to the closing `*`.
fn emphasised(after: &str) -> Option<&str> {
    let mut units = 0;
    for (at, c) in after.char_indices() {
        if c == '*' {
            let next = after[at + 1..].chars().next();
            let closes = next.is_none_or(|c| {
                is_space(c) || matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | ')')
            });
            return (at > 0 && closes).then(|| &after[..at]);
        }
        units += c.len_utf16();
        if c == '\n' || units > 120 {
            return None;
        }
    }
    None
}

/// "```[a-z]*\n?" in any case to nothing
fn fences(s: &str) -> String {
    let mut parts = s.split("```");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let part = part.trim_start_matches(|c: char| c.is_ascii_alphabetic());
        out.push_str(part.strip_prefix('\n').unwrap_or(part));
    }
    out
}

/// `\[([^\]\n]+)\]\((?:[^)\n]*)\)` to `$1`
fn links(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    // Where the next end of a label and of an address is. Kept, so that a row of `[` is not searched again for each of them.
    let (mut label, mut address) = (0, 0);
    let next = |known: &mut usize, from: usize, end: char| {
        if *known < from {
            *known = s[from..].find([end, '\n']).map_or(s.len(), |at| from + at);
        }
        *known
    };
    let mut at = 0;
    while let Some(open) = s[at..].find('[').map(|found| at + found) {
        out.push_str(&s[at..open]);
        let start = open + 1;
        let end = next(&mut label, start, ']');
        let close = (end > start && s[end..].starts_with("]("))
            .then(|| next(&mut address, end + 2, ')'))
            .filter(|close| s[*close..].starts_with(')'));
        if let Some(close) = close {
            out.push_str(&s[start..end]);
            at = close + 1;
        } else {
            out.push('[');
            at = start;
        }
    }
    out.push_str(&s[at..]);
    out
}

/// `[ \t]+$` to nothing
fn line_ends(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for line in s.split_inclusive(is_line_end) {
        let words = line.trim_end_matches(is_line_end);
        out.push_str(words.trim_end_matches(BLANK));
        out.push_str(&line[words.len()..]);
    }
    out
}

/// `\n{3,}` to `\n\n`
fn blank_lines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut breaks = 0;
    for c in s.chars() {
        breaks = if c == '\n' { breaks + 1 } else { 0 };
        if breaks <= 2 {
            out.push(c);
        }
    }
    out
}

/// `^\s*\*\*([^*\n]+?):?\*\*:?\s*$`: the words of a line that is a heading, without the colon.
fn heading(line: &str) -> Option<&str> {
    let after = trim_start(line).strip_prefix("**")?;
    let end = after.find('*').filter(|end| *end > 0)?;
    let rest = after[end..].strip_prefix("**")?;
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    if !trim(rest).is_empty() {
        return None;
    }
    let words = &after[..end];
    Some(
        words
            .strip_suffix(':')
            .filter(|w| !w.is_empty())
            .unwrap_or(words),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// `oracle/pure.ts` of the unit. `SHARED_LIB_55_FULL`: the folder of the whole recording, unpacked.
    #[test]
    fn answers_as_the_typescript() {
        let recorded = match std::env::var("SHARED_LIB_55_FULL") {
            Ok(full) => std::fs::read_to_string(full + "/shared-lib-55-text.jsonl").unwrap(),
            Err(_) => include_str!("../tests/fixtures/shared-lib-55-text.jsonl").to_owned(),
        };
        let mut wrong = Vec::new();
        for line in recorded.lines() {
            let (name, [text], expected): (String, [String; 1], String) =
                serde_json::from_str(line).unwrap();
            let got = match &*name {
                "strip" => strip_markdown(&text),
                "snippet" => {
                    let whole = plain_snippet(&text);
                    for max in [1, 40, 400] {
                        let part = plain_snippet_within(&text, max);
                        assert!(whole.starts_with(&part), "{max} of {text:?}");
                        assert!(
                            part == whole || utf16_len(&part) >= max,
                            "{max} of {text:?}"
                        );
                    }
                    whole
                }
                _ => unreachable!("{name}"),
            };
            if got != expected {
                wrong.push(format!("{line} but {got:?}"));
            }
        }
        assert!(recorded.lines().count() > 900);
        assert!(
            wrong.is_empty(),
            "{}: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(20)]
        );
    }

    #[test]
    fn a_hostile_text_takes_no_longer_than_a_plain_one() {
        let start = Instant::now();
        for piece in [
            "[", "[a](", "*", " *a", "**a", "***a\n", "`", "```", "_", "__a", " ", "\n", "- ", "#",
        ] {
            let text = piece.repeat(200_000 / piece.len());
            std::hint::black_box(strip_markdown(&text));
            std::hint::black_box(plain_snippet(&text));
        }
        // Seconds in a debug build. One step in the square of the length would need minutes.
        assert!(start.elapsed() < Duration::from_secs(60));
    }
}
