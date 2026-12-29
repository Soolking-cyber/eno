//! `src/lib/regex-source.ts`; unit `area:concierge#6`, note `area-concierge-6.md`.
//!
//! A regex source with its non-ASCII letters written as letters again (Bun writes them as escapes). The patterns this server
//! runs are exported after that step, so only a text comparison would call it.
//!
//! One difference: a lone surrogate cannot live in a Rust string, so its escape is kept.
#![warn(unused, clippy::all, clippy::todo)]

/// The hex digits after `\u` at `at`: `{1..6}` or, with `braces` false, exactly four. The code and how many units it took.
fn escape(u: &[u16], at: usize, braces: bool) -> Option<(u32, usize)> {
    let hex = |range: &[u16]| {
        range.iter().try_fold(0u32, |n, &c| {
            Some(n * 16 + char::from_u32(u32::from(c))?.to_digit(16)?)
        })
    };
    if !braces {
        return Some((hex(u.get(at..at + 4)?)?, 4));
    }
    if u.get(at) != Some(&u16::from(b'{')) {
        return None;
    }
    let digits = u.get(at + 1..)?;
    let len = digits.iter().take(7).position(|&c| c == u16::from(b'}'))?;
    if len == 0 || len > 6 {
        return None;
    }
    Some((hex(&digits[..len])?, len + 2))
}

/// One pass of `source.replace(/(?<!\\)((?:\\\\)*)\\u…/g, …)`: an escape counts after an odd run of backslashes.
fn pass(u: &[u16], braces: bool, unit_of: impl Fn(u32, &mut Vec<u16>) -> bool) -> Vec<u16> {
    let mut out = Vec::with_capacity(u.len());
    let (mut at, mut run) = (0, 0usize);
    while at < u.len() {
        let c = u[at];
        if c == u16::from(b'\\') {
            run += 1;
        } else {
            if c == u16::from(b'u')
                && run % 2 == 1
                && let Some((n, took)) = escape(u, at + 1, braces)
            {
                // The backslash that began the escape goes with it.
                out.pop();
                if unit_of(n, &mut out) {
                    at += 1 + took;
                    run = 0;
                    continue;
                }
                out.push(u16::from(b'\\'));
            }
            run = 0;
        }
        out.push(c);
        at += 1;
    }
    out
}

/// `regexSourceText`.
#[must_use]
pub fn regex_source_text(source: &str, flags: &str) -> String {
    let mut units: Vec<u16> = source.encode_utf16().collect();
    // `\u{…}` is an escape only under the u or v flag.
    if flags.contains(['u', 'v']) {
        units = pass(&units, true, |n, out| {
            if !(0x80..=0x10_ffff).contains(&n) {
                return false;
            }
            match char::from_u32(n) {
                Some(c) => out.extend_from_slice(c.encode_utf16(&mut [0; 2])),
                // A surrogate code point: the unit itself.
                None => out.push(u16::try_from(n).unwrap_or(u16::MAX)),
            }
            true
        });
    }
    units = pass(&units, false, |n, out| {
        let Ok(unit) = u16::try_from(n) else {
            return false;
        };
        if unit < 0x80 {
            return false;
        }
        out.push(unit);
        true
    });
    char::decode_utf16(units)
        .map(|c| match c {
            Ok(c) => c.to_string(),
            Err(lone) => format!("\\u{:04X}", lone.unpaired_surrogate()),
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn the_source_reads_as_in_typescript() {
        let (mut seen, mut lone) = (0, 0);
        for line in include_str!("../tests/fixtures/area-concierge-6-regex-source.jsonl").lines() {
            // A lone surrogate is written as null: the case is only run, not compared.
            let case: Value = js_compat::json::parse(line).unwrap();
            let got = regex_source_text(case[0].as_str().unwrap(), case[1].as_str().unwrap());
            match case[2].as_str() {
                Some(want) => {
                    assert_eq!(got, want, "{line}");
                    seen += 1;
                }
                None => lone += 1,
            }
        }
        assert!(seen > 900 && lone > 0, "{seen} {lone}");
    }
}
