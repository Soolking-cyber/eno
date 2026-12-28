//! `Buffer` base64.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};

/// `Buffer.from(bytes).toString('base64')`.
#[must_use]
pub fn encode(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// `Buffer.from(bytes).toString('base64url')`.
#[must_use]
pub fn encode_url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// `Buffer.from(s, 'base64')` and `Buffer.from(s, 'base64url')`, which read alike: either alphabet, anything else skipped, the
/// first `=` ends the text, and nothing is ever refused. Of each UTF-16 unit only the low byte is read: most emoji (D83D) end the text
/// like a `=`, and 中 (4E2D) counts as `-`. For a token whose spelling matters, compare it with its own
/// re-encoding.
#[must_use]
pub fn decode_lenient(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut held, mut bits) = (0_u32, 0);
    for byte in s
        .encode_utf16()
        .map(|unit| unit.to_le_bytes()[0])
        .take_while(|b| *b != b'=')
    {
        let six = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        held = held << 6 | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from(held >> bits).unwrap_or(0));
            held &= (1 << bits) - 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::decode_lenient;

    /// Bun 1.5.0 answered these.
    #[test]
    fn a_unit_is_read_by_its_low_byte() {
        for (text, bytes) in [
            ("😀Y21", &b""[..]),
            ("Y21😀Y21", b"cm"),
            ("中Y21", &[0xf9, 0x8d, 0xb5]),
            ("\u{10041}Y21", &[0x01, 0x8d, 0xb5]),
            ("Y2\u{2126}1", b"cm"),
            ("Y2é1", b"cm"),
        ] {
            assert_eq!(decode_lenient(text), bytes, "{text}");
        }
    }
}
