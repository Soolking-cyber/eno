//! `src/lib/vehicle-rental-listing.ts`; unit `shared:lib#65`, note `shared-lib-65.md`.
//!
//! The app calls only `redactContact` of it. The `stage*` functions and their helpers serve the importer scripts, which stay in TypeScript.
#![warn(clippy::all, unused)]

use js_compat::text::{is_space, trim};
use regress::Regex;
use std::sync::LazyLock;

struct Patterns {
    /// A line that is a contact block.
    line: Regex,
    link: Regex,
    phone: Regex,
}

/// Every letter is written in both cases instead of the `i` flag: with it `regress` also takes `ſ` for `s`, which JavaScript does not.
static PATTERNS: LazyLock<Result<Patterns, regress::Error>> = LazyLock::new(|| {
    Ok(Patterns {
        // `\b` is ASCII, so `liên hệ` and `điện thoại` only match beside an ASCII word character, as in TypeScript.
        line: Regex::new(concat!(
            r"\b([cC][oO][nN][tT][aA][cC][tT]|[wW][hH][aA][tT][sS]\s*[aA][pP][pP]|[zZ][aA][lL][oO]|[hH][oO][tT][lL][iI][nN][eE]",
            r"|[fF][iI][nN][dD] [uU][sS]|[cC][aA][lL][lL] [uU][sS]|[lL][iI][êÊ][nN] [hH][ệỆ]|[sS][đĐ][tT]",
            r"|[đĐ][iI][ệỆ][nN] [tT][hH][oO][ạẠ][iI])\b|\b[hH][eE][rR][eE]\.?\s*$",
        ))?,
        link: Regex::new(r"[hH][tT][tT][pP][sS]?:\/\/\S+|[wW][wW][wW]\.\S+")?,
        phone: Regex::new(
            r"(?<![\d.,])(?:\+84|84(?=[\s.\-]?[35789])|0)(?:[\s.\-]?\d){9,10}(?!\d)",
        )?,
    })
});

/// `text.replace(pattern /g, with)`; none of the patterns matches the empty string.
fn replace_all(text: &str, pattern: &Regex, with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut end = 0;
    for found in pattern.find_iter(text) {
        out.push_str(&text[end..found.start()]);
        out.push_str(with);
        end = found.end();
    }
    out.push_str(&text[end..]);
    out
}

/// Whether `patterns.line` can match: the pattern itself is slow, and hardly any line is about a contact.
fn may_be_contact(line: &str) -> bool {
    const WORDS: [&[u8]; 10] = [
        b"contact",
        b"whats",
        b"zalo",
        b"hotline",
        b"find us",
        b"call us",
        // The start of `liên hệ`, of `sđt` and of `điện thoại`, up to a letter with two forms, which share their first byte.
        b"li\xc3",
        b"s\xc4",
        b"\xc4\x91i",
        b"\xc4\x90i",
    ];
    let bytes = line.as_bytes();
    let starts = |at: usize, word: &[u8]| {
        let here = bytes.get(at..at + word.len());
        here.is_some_and(|here| here.eq_ignore_ascii_case(word))
    };
    let end = line.trim_end_matches(is_space);
    let end = end.strip_suffix('.').unwrap_or(end);
    if end
        .len()
        .checked_sub(4)
        .is_some_and(|at| starts(at, b"here"))
    {
        return true;
    }
    // `\b`: a word of ASCII letters begins where none was before, and `đ`, which is none to it, only right after one.
    let mut inside = false;
    bytes.iter().enumerate().any(|(at, b)| {
        let after_word = std::mem::replace(&mut inside, b.is_ascii_alphanumeric() || *b == b'_');
        let first = match b | 0x20 {
            0xe4 => after_word,
            b'c' | b'w' | b'z' | b'h' | b'f' | b'l' | b's' => !after_word,
            _ => false,
        };
        first && WORDS.iter().any(|word| starts(at, word))
    })
}

fn may_have_link(text: &str) -> bool {
    let www = |(dot, _): (usize, &str)| {
        let before = dot
            .checked_sub(3)
            .and_then(|at| text.as_bytes().get(at..dot));
        before.is_some_and(|before| before.eq_ignore_ascii_case(b"www"))
    };
    text.contains("://") || text.match_indices('.').any(www)
}

/// `replace_all(text, phone, "")`. A number lies in one stretch of digits and separators, so only a stretch with enough digits is read
/// with the pattern, together with the one character before it that the pattern looks at.
fn remove_phones(text: &str, phone: &Regex) -> String {
    let apart = |c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+') || is_space(c));
    let mut out = String::with_capacity(text.len());
    let (mut copied, mut from) = (0, 0);
    while let Some(found) = text[from..].find(|c: char| c.is_ascii_digit() || c == '+') {
        let start = from + found;
        let end = text[start..]
            .find(apart)
            .map_or(text.len(), |at| start + at);
        from = end;
        // The shortest is a 0 and nine digits.
        if text[start..end].bytes().filter(u8::is_ascii_digit).count() < 10 {
            continue;
        }
        let start = start - usize::from(text[..start].ends_with(['.', ',']));
        out.push_str(&text[copied..start]);
        out.push_str(&replace_all(&text[start..end], phone, ""));
        copied = end;
    }
    out.push_str(&text[copied..]);
    out
}

/// Every run of `least` or more characters that `is` accepts becomes `with`.
fn squeeze(text: &str, is: impl Fn(char) -> bool, least: usize, with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(&is) {
        let (before, from) = rest.split_at(at);
        let after = from.trim_start_matches(&is);
        let run = &from[..from.len() - after.len()];
        out.push_str(before);
        let long = run.chars().nth(least - 1).is_some();
        out.push_str(if long { with } else { run });
        rest = after;
    }
    out + rest
}

/// How many bytes at the start of `text` are ASCII letters, digits, `_` or one of `more` (ASCII).
fn run(text: &str, more: &[u8]) -> usize {
    text.bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || more.contains(b))
        .count()
}

/// `text.replace(/[\w.+-]+@[\w-]+\.[\w.]+/g, '')`, from each `@` outwards: the pattern would read a long word anew from every letter.
fn remove_emails(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // Where the text after the last address begins, and where the part before the next `@` may begin.
    let (mut copied, mut from) = (0, 0);
    while let Some(found) = text[from..].find('@') {
        let at = from + found;
        let name = text[from..at]
            .bytes()
            .rev()
            .take_while(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(b))
            .count();
        from = at + 1;
        let dot = from + run(&text[from..], b"-");
        if name == 0 || dot == from || !text[dot..].starts_with('.') {
            continue;
        }
        let rest = run(&text[dot + 1..], b".");
        if rest > 0 {
            out.push_str(&text[copied..at - name]);
            copied = dot + 1 + rest;
            from = copied;
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// `text.replace(/[ \t]+\n/g, '\n')`.
fn trim_line_ends(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        if lines.peek().is_some() {
            out.push_str(line.trim_end_matches([' ', '\t']));
            out.push('\n');
        } else {
            out.push_str(line);
        }
    }
    out
}

/// `redactContact`: contact lines, links, e-mail addresses and Vietnamese phone numbers out of a source text.
///
/// Takes time in proportion to the length, also for hostile text, but does not yield: a text without a cap, or many of them, belongs in
/// `spawn_blocking`.
#[must_use]
pub fn redact_contact(raw: &str) -> String {
    // The patterns are literals that the tests compile. Should one ever fail, publish nothing rather than a number.
    let Ok(patterns) = PATTERNS.as_ref() else {
        return String::new();
    };
    let raw = raw.replace('\r', "");
    let kept: Vec<&str> = raw
        .split('\n')
        .filter(|line| !may_be_contact(line) || patterns.line.find(line).is_none())
        .collect();
    let mut text = kept.join("\n");
    if may_have_link(&text) {
        text = replace_all(&text, &patterns.link, "");
    }
    let text = remove_emails(&text);
    let text = remove_phones(&text, &patterns.phone);
    let mut text = trim_line_ends(&text);
    if text.contains("\n\n\n") {
        text = squeeze(&text, |c| c == '\n', 3, "\n\n");
    }
    let mut pairs = text.as_bytes().windows(2);
    if pairs.any(|pair| matches!(pair, [b' ' | b'\t', b' ' | b'\t'])) {
        text = squeeze(&text, |c| matches!(c, ' ' | '\t'), 2, " ");
    }
    trim(&text).to_owned()
}

/// `VEHICLE_SELLER_IDS`: the vehicle import's storefronts.
#[must_use]
pub fn vehicle_seller_ids() -> [&'static str; 7] {
    [
        "vehicle-import-seller-mioto",
        "vehicle-import-seller-bonboncar",
        "vehicle-import-seller-janmotorbike",
        "vehicle-import-seller-theextramile",
        "vehicle-import-seller-dungmotorbikes",
        "vehicle-import-seller-tuanmotorbike",
        "vehicle-import-seller-rentabikevn",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `[input, output of the TypeScript]` a line.
    fn differences(recording: &str) -> (usize, Vec<String>) {
        let mut count = 0;
        let mut wrong = Vec::new();
        for line in recording.lines() {
            let Ok((input, expected)) = serde_json::from_str::<(String, String)>(line) else {
                wrong.push(format!("unreadable: {line}"));
                continue;
            };
            count += 1;
            let got = redact_contact(&input);
            if got != expected {
                wrong.push(format!("{input:?}: TypeScript {expected:?}, Rust {got:?}"));
            }
        }
        (count, wrong)
    }

    #[test]
    fn patterns_compile() {
        assert!(PATTERNS.is_ok());
    }

    #[test]
    fn redact_contact_as_typescript() {
        let (count, wrong) = differences(include_str!(
            "../tests/fixtures/vehicle_redact_contact.jsonl"
        ));
        assert!(count > 500, "{count}");
        assert!(
            wrong.is_empty(),
            "{} of {count}: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(20)]
        );
    }

    /// What is looked at before a pattern runs must never decide otherwise than the pattern. Texts made of pieces in every order of three
    /// or four, against every pattern run over the whole text.
    #[test]
    fn the_quick_looks_agree_with_the_patterns() {
        const PIECES: [&str; 40] = [
            "",
            " ",
            "\n",
            "  \n\n\n",
            "\t ",
            ".",
            ",",
            "-",
            "+",
            "a",
            "đ",
            "ê",
            "1",
            "84",
            "+84 ",
            "0909 123 456",
            "0912.345.678",
            "84-3123.45678",
            "012345678",
            "9012345678",
            "\u{a0}",
            "\u{feff}",
            "contact",
            "WhatsApp",
            "whats  app",
            "Zalo",
            "hotLine",
            "find us",
            "Call Us",
            "liên hệ",
            "LIÊN HỆ",
            "sđt",
            "SĐT",
            "điện thoại",
            "ĐIỆN THOẠI",
            "here",
            "Here. ",
            "https://a.vn/x",
            "WWW.b",
            "x@y.vn",
        ];
        let patterns = PATTERNS.as_ref().ok();
        let plain = |raw: &str| {
            let patterns = patterns?;
            let line = |line: &&str| patterns.line.find(line).is_none();
            let text = raw.split('\n').filter(line).collect::<Vec<_>>().join("\n");
            let text = remove_emails(&replace_all(&text, &patterns.link, ""));
            let text = trim_line_ends(&replace_all(&text, &patterns.phone, ""));
            let breaks = Regex::new(r"\n{3,}").ok()?;
            let blanks = Regex::new(r"[ \t]{2,}").ok()?;
            let text = replace_all(&text, &breaks, "\n\n");
            Some(trim(&replace_all(&text, &blanks, " ")).to_owned())
        };
        let check = |text: &str| assert_eq!(Some(redact_contact(text)), plain(text), "{text:?}");
        for a in PIECES {
            for b in PIECES {
                for c in PIECES {
                    check(&format!("{a}{b}{c}"));
                }
                check(&format!("a {a}{b}{a}{b} z"));
            }
        }
    }

    /// Text built to be slow: with a pattern that starts anew at every letter, eight times the length takes 64 times as long.
    #[test]
    fn hostile_text_stays_quick() {
        let time = |n: usize| {
            let long = "a".repeat(n);
            let start = std::time::Instant::now();
            assert_eq!(redact_contact(&long), long);
            assert_eq!(redact_contact(&format!("here{}x", " ".repeat(n))), "here x");
            assert_eq!(
                redact_contact(&format!("{long}@{long}")),
                format!("{long}@{long}")
            );
            assert_eq!(redact_contact(&format!("{long}@{long}.vn")), "");
            assert_eq!(redact_contact(&"a@".repeat(n)), "a@".repeat(n));
            assert_eq!(redact_contact(&format!("x{}\ny", "\t ".repeat(n))), "x\ny");
            start.elapsed()
        };
        assert_eq!(redact_contact(""), "");
        let (short, long) = (time(10_000), time(80_000));
        assert!(long < short * 32, "{short:?} {long:?}");
    }

    #[test]
    fn seller_ids_as_typescript() {
        assert_eq!(
            vehicle_seller_ids().join(","),
            "vehicle-import-seller-mioto,vehicle-import-seller-bonboncar,vehicle-import-seller-janmotorbike,vehicle-import-seller-theextramile,vehicle-import-seller-dungmotorbikes,vehicle-import-seller-tuanmotorbike,vehicle-import-seller-rentabikevn"
        );
    }
}
