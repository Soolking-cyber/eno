//! `src/lib/vehicle-rental-listing.ts`; unit `shared:lib#65`, note `shared-lib-65.md`.
//!
//! The app calls only `redactContact` of it. The `stage*` functions and their helpers serve the importer scripts, which stay in TypeScript.
#![warn(clippy::all, unused)]

use js_compat::text::trim;
use regress::Regex;
use std::sync::LazyLock;

struct Patterns {
    /// A line that is a contact block.
    line: Regex,
    link: Regex,
    phone: Regex,
    line_breaks: Regex,
    blanks: Regex,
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
        line_breaks: Regex::new(r"\n{3,}")?,
        blanks: Regex::new(r"[ \t]{2,}")?,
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
        .filter(|line| patterns.line.find(line).is_none())
        .collect();
    let text = replace_all(&kept.join("\n"), &patterns.link, "");
    let text = remove_emails(&text);
    let text = replace_all(&text, &patterns.phone, "");
    let text = trim_line_ends(&text);
    let text = replace_all(&text, &patterns.line_breaks, "\n\n");
    let text = replace_all(&text, &patterns.blanks, " ");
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
