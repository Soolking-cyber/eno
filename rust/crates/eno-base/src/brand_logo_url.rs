//! `src/lib/brand-logo-url.ts`; unit `area:brand-logo#1`, note `area-brand-logo-1.md`.
//!
//! Only what the logo route needs: the sanitiser and the URL stamp. `brandLogoUrl`, `brandLogoFit` and `isFullSvgLogo` stay in
//! TypeScript (the /brands page). That page runs the TypeScript sanitiser, so the two must refuse the same files.
//!
//! The patterns are the TypeScript ones, run by `regress` without the `u` flag, so that `\s` and `\b` are JavaScript's. Its case
//! folding is not quite: see [`searched`].

use std::{borrow::Cow, sync::LazyLock};

use js_compat::{
    number::integer_to_radix,
    text::{trim, trim_end},
};
use regress::Regex;

/// The `RangeError` of `String.fromCodePoint`: a numeric entity above U+10FFFF. The route answers 500.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodePointOutOfRange;

/// Anything here means the file is refused outright.
/// Rule 8 of TypeScript is in [`fetches`].
const ACTIVE_CONTENT: [&str; 7] = [
    r"<\s*(?:[a-z0-9_.-]+:)?script",
    r"<\s*(?:[a-z0-9_.-]+:)?(foreignObject|iframe|embed|object|handler|audio|video)",
    r"<\s*(?:[a-z0-9_.-]+:)?(set|animate|animateTransform|animateMotion|discard)\b",
    r#"[\s/"'`]on[a-z]+\s*="#,
    r"(javascript|vbscript|livescript)\s*:",
    r"data\s*:\s*(text\/|image\/svg)",
    r"<!ENTITY",
];
/// The two ends of rule 8; TypeScript has `[^>]*?(?:xlink\s*:\s*)?` between them.
const FETCHER: &str = r"<\s*(?:[a-z0-9_.-]+:)?(use|image)\b";
const OUTWARD: &str = r#"href\s*=\s*["']?(?!#|data:image\/(?:png|jpe?g|gif|webp))[^"'>\s]"#;

struct Patterns {
    svg_start: Regex,
    active: Vec<Regex>,
    fetcher: Regex,
    outward: Regex,
    xmlns: Regex,
    svg_name: Regex,
}

/// `None` only if a pattern does not compile (a test says they do); every logo is then refused.
static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let i = |source: &str| Regex::with_flags(source, "i").ok();
    Some(Patterns {
        svg_start: i(r"<svg[\s>]")?,
        active: ACTIVE_CONTENT
            .iter()
            .map(|rule| i(rule))
            .collect::<Option<_>>()?,
        fetcher: i(FETCHER)?,
        outward: i(OUTWARD)?,
        xmlns: i(r#"\sxmlns\s*=\s*("[^"]*"|'[^']*')"#)?,
        svg_name: i(r"^<svg\b")?,
    })
});

/// The text a pattern is run on. JavaScript without `u` never folds a non-ASCII letter to an ASCII one; `regress` takes `ſ` for
/// `s`. Such letters are swapped for a character of the same length that no pattern names, so what is found keeps its place.
/// `ı` and the Kelvin sign are the other two that case mapping turns into ASCII.
fn searched(s: &str) -> Cow<'_, str> {
    if !s.contains(['ſ', 'ı', '\u{212a}']) {
        return Cow::Borrowed(s);
    }
    Cow::Owned(s.replace(['ſ', 'ı'], "é").replace('\u{212a}', "☃"))
}

/// Rule 8: a `<use>` or `<image>` whose `href` leaves the file. As one pattern it scans on from every tag, which took 14 s for 60 000
/// characters of `<use `. Tag and `href` stand between the same two `>`, so the first tag of each stretch decides.
fn fetches(patterns: &Patterns, probe: &str) -> bool {
    probe.split('>').any(|stretch| {
        let tag = patterns.fetcher.find(stretch);
        tag.is_some_and(|tag| patterns.outward.find(&stretch[tag.end()..]).is_some())
    })
}

/// A curated logo's SVG, or `None` when it is not one or carries anything active. It refuses, it does not clean.
pub fn sanitize_brand_svg(logo_path: &str) -> Result<Option<String>, CodePointOutOfRange> {
    let Some(patterns) = PATTERNS.as_ref() else {
        return Ok(None);
    };
    let raw = trim(logo_path);
    let Some(start) = patterns.svg_start.find(&searched(raw)) else {
        return Ok(None);
    };
    let v = &raw[start.start()..];

    let probe = decode_entities(v)?;
    let probe = searched(&probe);
    if patterns
        .active
        .iter()
        .any(|rule| rule.find(&probe).is_some())
        || fetches(patterns, &probe)
    {
        return Ok(None);
    }

    // The namespace is forced: the first `<svg …>` loses its own quoted `xmlns` and gets the right one.
    // `v` starts with that tag. It is read in one walk, so no text costs more than its length.
    let Some(end) = v.find('>') else {
        return Ok(Some(v.to_owned()));
    };
    let (tag, rest) = v.split_at(end + 1);
    let mut tag = tag.to_owned();
    if let Some(own) = patterns.xmlns.find(&searched(&tag)) {
        let spaces_from = trim_end(&tag[..own.start()]).len();
        tag.replace_range(spaces_from..own.end(), "");
    }
    if let Some(name) = patterns.svg_name.find(&searched(&tag)) {
        tag.replace_range(name.range(), r#"<svg xmlns="http://www.w3.org/2000/svg""#);
    }
    Ok(Some(tag + rest))
}

/// The `?v=` stamp: FNV-1a, 32 bits, over the UTF-16 code units of the trimmed stored text, in base 36.
#[must_use]
pub fn brand_logo_stamp(logo_path: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for unit in trim(logo_path).encode_utf16() {
        h ^= u32::from(unit);
        h = h.wrapping_mul(0x0100_0193);
    }
    integer_to_radix(u64::from(h), 36)
}

/// `decodeEntities`: three passes, each over the output of the one before.
fn decode_entities(s: &str) -> Result<String, CodePointOutOfRange> {
    let hex = decode_numbers(s, "&#x", 16)?;
    let decimal = decode_numbers(&hex, "&#", 10)?;
    Ok(decode_names(&decimal))
}

/// `&#x([0-9a-f]+);?` (any case) for radix 16, `&#(\d+);?` for radix 10. A surrogate, which JavaScript keeps as half a character,
/// becomes U+FFFD: no rule tells the two apart.
fn decode_numbers(s: &str, prefix: &str, radix: u32) -> Result<String, CodePointOutOfRange> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let digits = rest
            .get(..prefix.len())
            .filter(|start| start.eq_ignore_ascii_case(prefix))
            .map(|_| &rest[prefix.len()..]);
        let length = digits.map_or(0, |d| {
            d.find(|c: char| !c.is_digit(radix)).unwrap_or(d.len())
        });
        let Some(digits) = digits.filter(|_| length > 0) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let mut code: u32 = 0;
        for c in digits[..length].chars() {
            let digit = c.to_digit(radix).ok_or(CodePointOutOfRange)?;
            code = code.saturating_mul(radix).saturating_add(digit);
        }
        if code > u32::from(char::MAX) {
            return Err(CodePointOutOfRange);
        }
        out.push(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
        rest = &digits[length..];
        rest = rest.strip_prefix(';').unwrap_or(rest);
    }
    out.push_str(rest);
    Ok(out)
}

/// `&(quot|apos|amp|lt|gt|Tab|NewLine|colon);?`, any case.
fn decode_names(s: &str) -> String {
    const NAMES: [(&str, char); 8] = [
        ("quot", '"'),
        ("apos", '\''),
        ("amp", '&'),
        ("lt", '<'),
        ("gt", '>'),
        ("tab", '\t'),
        ("newline", '\n'),
        ("colon", ':'),
    ];
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let named = NAMES.iter().find(|(name, _)| {
            rest.get(..name.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(name))
        });
        match named {
            Some((name, c)) => {
                out.push(*c);
                rest = &rest[name.len()..];
                rest = rest.strip_prefix(';').unwrap_or(rest);
            }
            None => out.push('&'),
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// Written by `w/area-brand-logo-1/oracle/lib.ts`, which runs the TypeScript.
    #[test]
    fn as_the_typescript_answers() {
        assert!(PATTERNS.is_some());
        let text = include_str!("../tests/fixtures/area-brand-logo-1.json");
        let cases: Vec<Value> = serde_json::from_str(text).unwrap();
        assert!(cases.len() > 500);
        let mut wrong = Vec::new();
        for case in &cases {
            let input = case["in"].as_str().unwrap();
            let got = match sanitize_brand_svg(input) {
                Ok(Some(svg)) => Value::from(svg),
                Ok(None) => Value::Null,
                Err(CodePointOutOfRange) => Value::from(false),
            };
            if got != case["out"] || brand_logo_stamp(input) != case["stamp"].as_str().unwrap() {
                wrong.push((input, got, &case["out"]));
            }
        }
        assert!(
            wrong.is_empty(),
            "{}: {:?}",
            wrong.len(),
            &wrong[..wrong.len().min(5)]
        );
    }

    /// The theSVG import (`src/lib/thesvg.ts`) stores up to 60 000 characters from an outside site; the admin form 20 000. Every pattern
    /// must stay about linear: a quadratic one needs minutes here without optimisation, a linear one about a second.
    #[test]
    fn hostile_text_at_the_import_cap_ends_soon() {
        for piece in [
            "<use ",
            "<use:",
            "<image href",
            "<use href=#a ",
            "<use href=\"\" ",
            "<svg ",
            " ",
            " xmlns",
            " xmlns=",
            "&",
            "&#",
            "&#x",
            "&#1",
            "&amp",
            "<",
            "< ",
            "<a:",
            "a.",
            " on",
            "onx ",
            "data ",
            "data:",
            "javascript ",
            "href= ",
        ] {
            for (start, end) in [("<svg ", "</svg"), ("<svg><p on", "/></svg>")] {
                let filler = piece.repeat((60_000 - start.len() - end.len()) / piece.len());
                let started = std::time::Instant::now();
                let _ = sanitize_brand_svg(&format!("{start}{filler}{end}"));
                let took = started.elapsed();
                assert!(took.as_secs() < 20, "{start:?} {piece:?}: {took:?}");
            }
        }
    }
}
