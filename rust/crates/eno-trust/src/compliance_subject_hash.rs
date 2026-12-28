//! `src/lib/compliance/subject-hash.ts`; unit `shared:lib/compliance#2`, note `shared-lib_compliance-2.md`.
//!
//! A document number is kept only as a keyed hash: enough to see one document used twice, not to read the number.
#![warn(unused, clippy::all, clippy::todo)]

use eno_core::cx::Config;
use hmac::{Hmac, KeyInit, Mac};
use js_compat::text;
use sha2::Sha256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HashError {
    #[error("IDENTITY_HASH_PEPPER is not set — refusing to hash an identity without a key")]
    MissingPepper,
    #[error("hmacSubject: empty identifier after normalisation")]
    Empty,
}

/// Asked at every use: without a key of at least 32 characters no identity is hashed.
fn pepper(config: &Config) -> Result<&str, HashError> {
    config
        .get("IDENTITY_HASH_PEPPER")
        .filter(|pepper| text::utf16_len(pepper) >= 32)
        .ok_or(HashError::MissingPepper)
}

#[must_use]
pub fn identity_hashing_available(config: &Config) -> bool {
    pepper(config).is_ok()
}

/// `raw` as it stands on the document or in its machine-readable lines; `issuer` the country that numbered it.
pub fn hmac_subject(config: &Config, raw: &str, issuer: Option<&str>) -> Result<String, HashError> {
    let bare: String = raw
        .chars()
        .filter(|c| !text::is_space(*c) && !matches!(c, '<' | '-'))
        .collect();
    let number = text::to_upper_case(&bare);
    if number.is_empty() {
        return Err(HashError::Empty);
    }
    let mut mac = Hmac::<Sha256>::new_from_slice(pepper(config)?.as_bytes())
        .map_err(|_| HashError::MissingPepper)?;
    mac.update(text::to_upper_case(issuer.unwrap_or_default()).as_bytes());
    mac.update(b":");
    mac.update(number.as_bytes());
    let digest = mac.finalize().into_bytes();
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// `Buffer.from(text, 'hex')`: up to the first pair that is none.
fn unhex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .as_chunks()
        .0
        .iter()
        .map_while(|[high, low]| {
            let digit = |c: u8| char::from(c).to_digit(16);
            u8::try_from(digit(*high)? * 16 + digit(*low)?).ok()
        })
        .collect()
}

/// In constant time. A hash beside a text that is none is a no; that both are hashes is for the
/// caller to know.
#[must_use]
pub fn subject_hash_equals(a: &str, b: &str) -> bool {
    if text::utf16_len(a) != text::utf16_len(b) {
        return false;
    }
    let (a, b) = (unhex(a), unhex(b));
    a.len() == b.len() && a.iter().zip(&b).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}
