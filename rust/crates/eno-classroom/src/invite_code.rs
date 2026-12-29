//! `src/lib/classroom/invite-code.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.
//!
//! The code in the link of a seat, good once: twelve letters and digits without look-alikes (no 0 and o, no 1, l and i), for it is read
//! aloud and typed from a printed label. About 59 bits.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::{to_lower_case, trim};

const ALPHABET: &[u8; 31] = b"abcdefghjkmnpqrstuvwxyz23456789";
const LENGTH: usize = 12;

#[must_use]
pub fn is_invite_code_shape(v: &str) -> bool {
    v.len() == LENGTH && v.bytes().all(|b| ALPHABET.contains(&b))
}

/// A code as a person brings it, in the shape it is stored: iOS makes the first letter typed a capital.
#[must_use]
pub fn normalize_invite_code(v: &str) -> String {
    to_lower_case(trim(v))
}

/// A fresh code. A byte at or above the last whole multiple of the alphabet is thrown away, so every letter is equally likely.
#[must_use]
pub fn invite_code_from(mut random: impl FnMut(&mut [u8; 24])) -> String {
    let mut code = String::with_capacity(LENGTH);
    loop {
        let mut bytes = [0; 24];
        random(&mut bytes);
        for byte in bytes.map(usize::from) {
            if byte >= 256 - 256 % ALPHABET.len() {
                continue;
            }
            code.push(char::from(ALPHABET[byte % ALPHABET.len()]));
            if code.len() == LENGTH {
                return code;
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn codes_as_in_typescript() {
        let mut seen = [0; 2];
        for line in include_str!("../tests/fixtures/area-classroom-2-pure.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            if case[0] == "invite" {
                let text = case[1].as_str().unwrap();
                let ours = json!([is_invite_code_shape(text), normalize_invite_code(text)]);
                assert_eq!(ours, case[2], "{line}");
                seen[0] += 1;
            } else if case[0] == "inviteFrom" {
                let mut asked = 0;
                let ours = invite_code_from(|bytes| {
                    let given = js_compat::base64::decode_lenient(case[1][asked].as_str().unwrap());
                    bytes.copy_from_slice(&given);
                    asked += 1;
                });
                assert_eq!(json!([ours, asked]), case[2], "{line}");
                seen[1] += 1;
            }
        }
        assert!(seen[0] > 25 && seen[1] > 25, "{seen:?}");
    }
}
