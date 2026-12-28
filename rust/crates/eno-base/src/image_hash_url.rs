//! `src/lib/image-hash-url.ts`; unit `shared:lib#21`, note `shared-lib-21.md`.
//!
//! A stored photo carries its dHash in its name (`…-h<16 hex>.webp`), so the photos of a listing can be compared from their addresses.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt::Write;

/// Two photos this near are the same shot; different shots are about 25 apart.
pub const SAME_ANGLE_THRESHOLD: u32 = 10;

/// The first `-h`, 16 hex digits and a dot, anywhere in the text; the digits in lower case.
#[must_use]
pub fn hash_from_url(url: &str) -> Option<String> {
    let hash = url.as_bytes().windows(19).find_map(|at| match at {
        [b'-', b'h' | b'H', hash @ .., b'.'] if hash.iter().all(u8::is_ascii_hexdigit) => {
            Some(hash)
        }
        _ => None,
    })?;
    Some(
        hash.iter()
            .map(|&b| char::from(b.to_ascii_lowercase()))
            .collect(),
    )
}

/// How many bits differ; 64 for texts of different length. A character that is no hex digit counts as 0.
#[must_use]
pub fn hamming_hex(a: &str, b: &str) -> u32 {
    let digit = |unit: u16| {
        let c = char::from_u32(u32::from(unit));
        c.and_then(|c| c.to_digit(16)).unwrap_or(0)
    };
    let (mut a, mut b) = (a.encode_utf16(), b.encode_utf16());
    let mut bits = 0;
    loop {
        match (a.next(), b.next()) {
            (Some(a), Some(b)) => bits += (digit(a) ^ digit(b)).count_ones(),
            (None, None) => return bits,
            _ => return 64,
        }
    }
}

/// The 64 characters `0` and `1` that Postgres reads as `bit(64)`.
#[must_use]
pub fn hex_to_bits(hex: &str) -> String {
    let mut bits = String::with_capacity(64);
    for c in hex.chars().take(16) {
        // Writing to a String cannot fail.
        let _ = write!(bits, "{:04b}", c.to_digit(16).unwrap_or(0));
    }
    format!("{bits:0<64}")
}

/// How many different shots there are: a photo within `threshold` of the first one of a group belongs to it. A photo without a hash counts
/// as different.
#[must_use]
pub fn count_distinct_angles(urls: &[String], threshold: u32) -> usize {
    let mut firsts: Vec<String> = Vec::new();
    let mut unhashed = 0;
    for url in urls {
        match hash_from_url(url) {
            None => unhashed += 1,
            Some(hash) if firsts.iter().any(|f| hamming_hex(f, &hash) <= threshold) => {}
            Some(hash) => firsts.push(hash),
        }
    }
    firsts.len() + unhashed
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::image_hash::{image_overlap, is_image_repost};
    use serde_json::{Value, json};

    /// Recorded by `w/shared-lib-21/oracle/pure.ts`; `ENO_SL21_HASH` names the full recording.
    #[test]
    fn as_the_typescript() {
        let more =
            std::env::var("ENO_SL21_HASH").map(|path| std::fs::read_to_string(path).unwrap());
        let cases = include_str!("../tests/fixtures/shared-lib-21-hash.jsonl");
        let mut n = 0;
        for line in cases.lines().chain(more.iter().flat_map(|m| m.lines())) {
            let (name, args, want): (String, Vec<Value>, Value) =
                serde_json::from_str(line).unwrap();
            let text = |i: usize| args[i].as_str().unwrap();
            let list =
                |i: usize| -> Vec<String> { serde_json::from_value(args[i].clone()).unwrap() };
            let limit = |i: usize| u32::try_from(args[i].as_u64().unwrap()).unwrap();
            let got = match name.as_str() {
                "hash" => json!(hash_from_url(text(0))),
                "hamming" => json!(hamming_hex(text(0), text(1))),
                "bits" => json!(hex_to_bits(text(0))),
                "angles" => json!(count_distinct_angles(&list(0), limit(1))),
                "overlap" => {
                    let (a, b) = (list(0), list(1));
                    json!([
                        image_overlap(&a, &b, limit(2)),
                        is_image_repost(&a, &b, limit(2))
                    ])
                }
                other => unreachable!("{other}"),
            };
            assert_eq!(got, want, "{line}");
            n += 1;
        }
        assert!(n > 300, "{n}");
    }
}
