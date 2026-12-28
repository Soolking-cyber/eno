//! `src/lib/x402/cdp-jwt.ts`; unit `shared:lib/x402#1`, note `shared-lib_x402-1.md`.
//!
//! The token Coinbase's CDP API wants with every facilitator call. It holds for one method and path, for two minutes.

use std::fmt;

use aws_lc_rs::{
    rand::{self, SystemRandom},
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, Ed25519KeyPair},
};
use js_compat::{base64, json, text};
use rustls_pki_types::{PrivateKeyDer, pem::PemObject};
use serde::Serialize;

/// The call the token is for.
#[derive(Clone, Copy)]
pub struct JwtFor<'a> {
    pub key_id: &'a str,
    /// An Ed25519 key (base64 of its 32 secret and 32 public bytes), or a P-256 key as PEM, where `\n` may be written as two characters.
    pub secret: &'a str,
    pub method: &'a str,
    pub host: &'a str,
    pub path: &'a str,
}

/// It holds a secret, which must not reach a log.
impl fmt::Debug for JwtFor<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JwtFor").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JwtError {
    /// Neither PEM nor 64 bytes in base64.
    Format,
    /// The public half does not belong to the secret one.
    Pair,
    /// PEM that holds no P-256 private key.
    Pem,
    /// The token could not be written or signed.
    Unsigned,
}

impl fmt::Display for JwtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Format => "cdp_key_format",
            Self::Pair => "cdp_key_pair",
            Self::Pem => "cdp_key_not_ec",
            Self::Unsigned => "cdp_jwt_unsigned",
        })
    }
}

impl std::error::Error for JwtError {}

enum Key {
    Ed25519(Ed25519KeyPair),
    P256(EcdsaKeyPair),
}

impl Key {
    fn read(secret: &str) -> Result<Self, JwtError> {
        let pem = secret.replace("\\n", "\n");
        if pem.contains("-----BEGIN") {
            let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
            let pem = as_openssl_reads(&pem);
            let der = PrivateKeyDer::from_pem_slice(pem.as_bytes()).map_err(|_| JwtError::Pem)?;
            let key = match &der {
                PrivateKeyDer::Pkcs8(der) => {
                    EcdsaKeyPair::from_pkcs8(alg, der.secret_pkcs8_der()).ok()
                }
                PrivateKeyDer::Sec1(der) => {
                    EcdsaKeyPair::from_private_key_der(alg, der.secret_sec1_der()).ok()
                }
                _ => None,
            };
            return key.map(Self::P256).ok_or(JwtError::Pem);
        }
        let raw = base64::decode_lenient(secret);
        let (seed, public) = raw
            .split_at_checked(32)
            .filter(|(_, public)| public.len() == 32)
            .ok_or(JwtError::Format)?;
        Ed25519KeyPair::from_seed_and_public_key(seed, public)
            .map(Self::Ed25519)
            .map_err(|_| JwtError::Pair)
    }

    fn sign(&self, text: &str) -> Result<String, JwtError> {
        let signature = match self {
            Self::Ed25519(key) => key.try_sign(text.as_bytes()),
            Self::P256(key) => key.sign(&SystemRandom::new(), text.as_bytes()),
        };
        signature
            .map(|signature| base64::encode_url(signature.as_ref()))
            .map_err(|_| JwtError::Unsigned)
    }
}

/// Its lines end at `\n` only, and whatever is no printable ASCII is dropped from their ends. The parser here takes a lone `\r` for a new
/// line and a tab at the end for a fault.
fn as_openssl_reads(pem: &str) -> String {
    let ends = |c: char| c <= ' ' || !c.is_ascii();
    let lines: Vec<&str> = pem
        .split('\n')
        .map(|line| line.trim_end_matches(ends))
        .collect();
    lines.join("\n").replace('\r', "")
}

#[derive(Serialize)]
struct Header<'a> {
    alg: &'static str,
    kid: &'a str,
    typ: &'static str,
    nonce: String,
}

#[derive(Serialize)]
struct Claims<'a> {
    sub: &'a str,
    iss: &'static str,
    uris: [String; 1],
    iat: i64,
    nbf: i64,
    exp: i64,
}

/// `now_sec`: whole seconds since 1970.
///
/// # Errors
/// When the key cannot be used.
pub fn cdp_jwt(p: JwtFor<'_>, now_sec: i64) -> Result<String, JwtError> {
    let mut nonce = [0; 16];
    rand::fill(&mut nonce).map_err(|_| JwtError::Unsigned)?;
    jwt(p, now_sec, nonce)
}

fn jwt(p: JwtFor<'_>, now_sec: i64, nonce: [u8; 16]) -> Result<String, JwtError> {
    let key = Key::read(p.secret)?;
    let header = Header {
        alg: match key {
            Key::Ed25519(_) => "EdDSA",
            Key::P256(_) => "ES256",
        },
        kid: p.key_id,
        typ: "JWT",
        nonce: nonce.iter().map(|byte| format!("{byte:02x}")).collect(),
    };
    let method = text::to_upper_case(p.method);
    let claims = Claims {
        sub: p.key_id,
        iss: "cdp",
        uris: [format!("{method} {}{}", p.host, p.path)],
        iat: now_sec,
        nbf: now_sec,
        exp: now_sec + 120,
    };
    let input = format!("{}.{}", part(&header)?, part(&claims)?);
    let signature = key.sign(&input)?;
    Ok(format!("{input}.{signature}"))
}

fn part<T: Serialize>(value: &T) -> Result<String, JwtError> {
    let text = json::stringify(value).map_err(|_| JwtError::Unsigned)?;
    Ok(base64::encode_url(text.as_bytes()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED, KeyPair, UnparsedPublicKey};

    use super::*;
    use crate::x402_config::testing::lines;

    /// The recording holds neither a key nor a token in its written form: a key made for this test stands in `jwt-keys.json` as the hex of
    /// its bytes, a case says which pieces of its base64 stand where (`‹k1:0-64›`), and a token is its two JSON texts and its signature.
    fn written(secret: &str) -> String {
        let keys = include_str!("../tests/fixtures/x402/jwt-keys.json");
        let keys: std::collections::BTreeMap<String, String> = serde_json::from_str(keys).unwrap();
        let mut out = secret.replace("‹begin ", "-----BEGIN ");
        for (name, hex) in &keys {
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
                .collect();
            let text = base64::encode(&bytes);
            while let Some((before, rest)) = out.split_once(&format!("‹{name}:")) {
                let (range, after) = rest.split_once('›').unwrap();
                let (from, to) = range.split_once('-').unwrap();
                let piece = &text[from.parse().unwrap()..to.parse().unwrap()];
                out = format!("{before}{piece}{after}");
            }
        }
        out
    }

    #[test]
    fn the_token_is_the_one_typescript_makes() {
        for case in lines("jwt") {
            let what = case["what"].as_str().unwrap();
            let of = |name: &str| case["p"][name].as_str().unwrap().to_owned();
            let (key_id, method, host, path) = (of("keyId"), of("method"), of("host"), of("path"));
            let secret = written(&of("secret"));
            let p = JwtFor {
                key_id: &key_id,
                secret: &secret,
                method: &method,
                host: &host,
                path: &path,
            };
            let theirs = case.get("ok").map(|token| {
                let part = |at: usize| token[at].as_str().unwrap();
                let coded = |at: usize| base64::encode_url(part(at).as_bytes());
                format!("{}.{}.{}", coded(0), coded(1), part(2))
            });
            let theirs = theirs.as_deref();
            // Node signs with any curve and calls it ES256; Coinbase gives out P-256 keys only. The mark is gone once the configuration is
            // read.
            let refused = what == "p-384" || what.ends_with("byte-order mark");
            // Node wants the name of the curve; the key is good without it.
            if what == "sec1 that names no curve" {
                assert!(theirs.is_none());
                jwt(p, 1000, [0; 16]).unwrap();
                continue;
            }
            let Some(theirs) = theirs.filter(|_| !refused) else {
                let error = jwt(p, 1000, [0; 16]).expect_err(what);
                assert_eq!(
                    error == JwtError::Format,
                    case["error"] == "cdp_key_format",
                    "{what}"
                );
                continue;
            };
            let parts: Vec<&str> = theirs.split('.').collect();
            let header = json::parse_bytes(&base64::decode_lenient(parts[0])).unwrap();
            let hex = header["nonce"].as_str().unwrap();
            let nonce =
                std::array::from_fn(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap());
            let ours = jwt(p, 1000, nonce).expect(what);
            match Key::read(&secret).unwrap() {
                Key::Ed25519(_) => assert_eq!(ours, theirs, "{what}"),
                Key::P256(key) => {
                    let (signed, own) = ours.rsplit_once('.').unwrap();
                    assert_eq!(Some((signed, parts[2])), theirs.rsplit_once('.'), "{what}");
                    let public = key.public_key().as_ref();
                    let public = UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, public);
                    for signature in [own, parts[2]] {
                        let signature = base64::decode_lenient(signature);
                        assert_eq!(signature.len(), 64);
                        public.verify(signed.as_bytes(), &signature).unwrap();
                    }
                }
            }
        }
    }

    #[test]
    fn no_two_tokens_are_alike_and_the_secret_is_not_printed() {
        let secret = lines("jwt")[0]["p"]["secret"].as_str().unwrap().to_owned();
        let p = JwtFor {
            key_id: "k",
            secret: &secret,
            method: "POST",
            host: "h",
            path: "/",
        };
        assert_ne!(cdp_jwt(p, 1).unwrap(), cdp_jwt(p, 1).unwrap());
        assert_eq!(format!("{p:?}"), "JwtFor { .. }");
    }
}
