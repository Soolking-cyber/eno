//! `src/lib/concierge/json-stream.ts`; unit `area:concierge#5`, note `area-concierge-5.md`.
//!
//! Reads the concierge's answer while it is written: top-level members only, so a nested key is never taken for one.
//!
//! One listed difference: a `\u` escape that is half of a surrogate pair cannot be held by a Rust string. A trailing high half is
//! dropped (the next delta brings the whole character), any other lone half is U+FFFD.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::{number::parse_int, text::is_space};

/// A key that `JSON.parse` refuses (a bad escape, a raw control character): the TypeScript throws.
#[derive(Clone, Debug)]
pub struct KeyError {}

/// One top-level member of a JSON object still being written: its key, its raw value text so far, and whether it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub key: String,
    pub raw: String,
    pub complete: bool,
}

/// End (exclusive) of the string opening at `from`, or None while it is still being written. Bytes are enough: `"` and `\` are ASCII,
/// and no byte of a longer character is either.
fn str_end(json: &[u8], from: usize) -> Option<usize> {
    let mut j = from + 1;
    while j < json.len() {
        match json[j] {
            b'\\' => j += 1,
            b'"' => return Some(j + 1),
            _ => {}
        }
        j += 1;
    }
    None
}

fn skip_space(json: &[u8], mut i: usize) -> usize {
    while json.get(i).is_some_and(|c| b" \n\r\t".contains(c)) {
        i += 1;
    }
    i
}

/// The top-level members of a (possibly unfinished) JSON object.
///
/// # Errors
/// [`KeyError`].
pub fn top_level_members(json: &str) -> Result<Vec<Member>, KeyError> {
    let b = json.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let Some(open) = json.find('{') else {
        return Ok(out);
    };
    let mut i = open + 1;
    // Every index a slice is cut at is that of an ASCII byte, or the start of a whole character.
    let text = |from: usize, to: usize| json.get(from..to).unwrap_or_default().to_owned();
    loop {
        i = skip_space(b, i);
        if b.get(i) == Some(&b',') {
            i = skip_space(b, i + 1);
        }
        if b.get(i) != Some(&b'"') {
            return Ok(out);
        }
        let Some(key_end) = str_end(b, i) else {
            return Ok(out);
        };
        let key = match js_compat::json::parse(&text(i, key_end)) {
            Ok(serde_json::Value::String(key)) => key,
            _ => return Err(KeyError {}),
        };
        i = skip_space(b, key_end);
        if b.get(i) != Some(&b':') {
            return Ok(out);
        }
        i = skip_space(b, i + 1);
        if i >= n {
            return Ok(out);
        }
        let start = i;
        let end = match b[i] {
            b'"' => str_end(b, i),
            b'{' | b'[' => {
                let mut depth = 0_i64;
                let mut end = None;
                let mut j = i;
                while j < n {
                    match b[j] {
                        b'"' => {
                            let Some(e) = str_end(b, j) else { break };
                            j = e;
                            continue;
                        }
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => {
                            depth -= 1;
                            if depth == 0 {
                                end = Some(j + 1);
                                break;
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                end
            }
            // A number, true, false or null: complete once a delimiter follows it.
            _ => json.get(i..).and_then(|rest| {
                rest.char_indices()
                    .find(|&(_, c)| c == ',' || c == '}' || is_space(c))
                    .map(|(at, _)| i + at)
            }),
        };
        let Some(end) = end else {
            out.push(Member {
                key,
                raw: text(start, n),
                complete: false,
            });
            return Ok(out);
        };
        out.push(Member {
            key,
            raw: text(start, end),
            complete: true,
        });
        i = end;
    }
}

/// The text of a (possibly unfinished) JSON string literal, escapes decoded; an escape cut in half waits for more.
#[must_use]
pub fn partial_text(raw: &str) -> String {
    let units: Vec<u16> = raw.encode_utf16().collect();
    let mut out: Vec<u16> = Vec::with_capacity(units.len());
    // Index 1 whatever the first unit is.
    let mut i = 1;
    while i < units.len() {
        let c = units[i];
        if c == u16::from(b'"') {
            break;
        }
        if c != u16::from(b'\\') {
            out.push(c);
            i += 1;
            continue;
        }
        let Some(&next) = units.get(i + 1) else { break };
        if next == u16::from(b'u') {
            let Some(hex) = units.get(i + 2..i + 6) else {
                break;
            };
            out.push(char_code(&String::from_utf16_lossy(hex)));
            i += 6;
            continue;
        }
        out.push(match u8::try_from(next) {
            Ok(b'n') => 0x0a,
            Ok(b't') => 0x09,
            Ok(b'r') => 0x0d,
            Ok(b'b') => 0x08,
            Ok(b'f') => 0x0c,
            _ => next,
        });
        i += 2;
    }
    if out.last().is_some_and(|u| (0xd800..0xdc00).contains(u)) {
        out.pop();
    }
    String::from_utf16_lossy(&out)
}

/// `String.fromCharCode(parseInt(h, 16))`: lenient, NaN is U+0000, a negative number wraps.
fn char_code(hex: &str) -> u16 {
    let n = parse_int(hex, Some(16));
    if n.is_finite() {
        // Four characters: far inside i64. ToUint16 is the low sixteen bits.
        (n as i64).rem_euclid(0x1_0000) as u16
    } else {
        0
    }
}

#[cfg(test)]
#[path = "json_stream_tests.rs"]
mod tests;
