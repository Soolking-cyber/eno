//! `src/lib/unsubscribe-token.ts`; unit `shared:lib#63`, note `shared-lib-63.md`.
//!
//! The link in every mail that stops the mails. ⛔ Links in inboxes must keep working: the bytes are TypeScript's, and a new base secret
//! ends them all.
#![warn(unused, clippy::all, clippy::todo)]

use eno_guard::Secret;
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use js_compat::base64::encode_url;
use sha2::Sha256;

/// Made once, when the server starts.
#[derive(Clone)]
pub struct UnsubscribeKey(Hmac<Sha256>);

/// A secret: never in a log.
impl std::fmt::Debug for UnsubscribeKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UnsubscribeKey")
    }
}

/// `HMAC-SHA256` under a key derived from one of the server's secrets. For [`crate::unsubscribe_token`] and the handles of a block list.
#[must_use]
pub fn derived_key(secret: &[u8], salt: &[u8], info: &[u8]) -> Option<Hmac<Sha256>> {
    let mut key = [0; 32];
    Hkdf::<Sha256>::new(Some(salt), secret)
        .expand(info, &mut key)
        .ok()?;
    Hmac::new_from_slice(&key).ok()
}

impl UnsubscribeKey {
    /// `SUPABASE_SECRET_KEY`, else `CRON_SECRET`; an empty one counts as not set. ⚠️ Decision 37 keeps the first from Rust: both servers must
    /// be given the same one.
    #[must_use]
    pub fn from_env<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Option<Self> {
        let set = |name: &str| get(name).filter(|value| !value.is_empty());
        let secret = set("SUPABASE_SECRET_KEY").or_else(|| set("CRON_SECRET"))?;
        derived_key(secret.as_bytes(), b"eno-unsub-v1", b"email-unsubscribe").map(Self)
    }

    fn mac(&self, profile_id: &str) -> Hmac<Sha256> {
        self.0.clone().chain_update(profile_id)
    }

    /// `<profile id>.<signature>`; `None` for an empty id.
    #[must_use]
    pub fn mint(&self, profile_id: &str) -> Option<String> {
        let signature = encode_url(&self.mac(profile_id).finalize().into_bytes());
        (!profile_id.is_empty()).then(|| format!("{profile_id}.{signature}"))
    }

    /// The profile a token names, when the signature is ours to the letter: other text that decodes to the same bytes is refused, as in
    /// TypeScript.
    #[must_use]
    pub fn verify<'t>(&self, token: &'t str) -> Option<&'t str> {
        let (profile_id, signature) = token.rsplit_once('.')?;
        if profile_id.is_empty() {
            return None;
        }
        let ours = encode_url(&self.mac(profile_id).finalize().into_bytes());
        Secret::new(&ours)?
            .is(signature.as_bytes())
            .then_some(profile_id)
    }
}
