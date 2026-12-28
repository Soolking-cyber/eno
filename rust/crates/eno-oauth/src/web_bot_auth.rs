//! `src/lib/web-bot-auth.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! The public key our own bots sign their requests with, for sites that check them. ⛔ The private key is in the owner's vault only. The
//! signature over the directory is made outside the code and ends with the key, on 2027-11-17; a new key needs a new signature.
#![warn(unused, clippy::all, clippy::todo)]

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The one host the signature covers.
const AUTHORITY: &str = "eno.vn";

const KEY_X: &str = "dfpn_m_KA2lGwJAcmFkIu7q7YC3cnUfvlOTlFiVZnd8";
/// The thumbprint of the key (RFC 7638).
const KEY_ID: &str = "DfjoY5qxzSrJrlBCw3QQTLb3LMtdvc-4aIpcty8i7wI";
const NOT_BEFORE: i64 = 1_794_893_554;
const EXPIRES: i64 = 1_826_429_554;

pub const DIRECTORY_SIGNATURE_INPUT: &str = "sig1=(\"@authority\";req);alg=\"ed25519\";keyid=\"DfjoY5qxzSrJrlBCw3QQTLb3LMtdvc-4aIpcty8i7wI\";tag=\"http-message-signatures-directory\";created=1794893554;expires=1826429554";
pub const DIRECTORY_SIGNATURE: &str = "sig1=:0QH+tloJIsynot6BYTcEo3OJB7OMneN0fYKzsU2PxG+rRJHSFp8QHCwfetnyJRtDeTA+7tJaFihCE0ZbEVN3Bg==:";

pub const DIRECTORY_CONTENT_TYPE: &str = "application/http-message-signatures-directory+json";

#[must_use]
pub fn key_directory() -> Value {
    json!({
        "keys": [{
            "kty": "OKP",
            "crv": "Ed25519",
            "x": KEY_X,
            "kid": KEY_ID,
            "alg": "EdDSA",
            "use": "sig",
            "nbf": NOT_BEFORE,
            "exp": EXPIRES,
        }],
    })
}

/// Whether the two signature headers go with the directory: for any other `Host` they would be wrong.
#[must_use]
pub fn directory_signed_for(host: Option<&str>) -> bool {
    let host = host.unwrap_or_default();
    let name = match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    name.eq_ignore_ascii_case(AUTHORITY)
}

/// The `ETag` of a document that is the same for everybody: 27 characters of its SHA-256.
#[must_use]
pub fn document_etag(body: &str) -> String {
    let mut hash = js_compat::base64::encode_url(&Sha256::digest(body.as_bytes()));
    hash.truncate(27);
    format!("\"{hash}\"")
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn the_key_is_named_by_its_thumbprint_and_signed_for_its_whole_life() {
        let key = format!(r#"{{"crv":"Ed25519","kty":"OKP","x":"{KEY_X}"}}"#);
        let thumbprint = js_compat::base64::encode_url(&Sha256::digest(key.as_bytes()));
        assert_eq!(thumbprint, KEY_ID);
        let life = format!(";created={NOT_BEFORE};expires={EXPIRES}");
        assert!(DIRECTORY_SIGNATURE_INPUT.ends_with(&life));
        assert!(DIRECTORY_SIGNATURE_INPUT.contains(&format!("keyid=\"{KEY_ID}\"")));
        assert_eq!(key_directory()["keys"][0].get("d"), None);
    }

    /// Fails a month before the signature ends, as in TypeScript: then the owner must sign again.
    #[test]
    fn the_signature_has_a_month_left() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(i64::MAX, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
        assert!(EXPIRES - 30 * 24 * 3600 > now, "sign the directory again");
    }
}
