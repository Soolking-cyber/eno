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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;
    use sha2::Digest;

    fn sha(text: &str) -> String {
        let hash = Sha256::digest(text);
        hash.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// The changes `oracle/pure.ts` made to a token before it asked `verifyUnsubscribeToken`.
    fn edited(edit: &str, id: &str, token: &str) -> String {
        let (_, sig) = token.rsplit_once('.').unwrap();
        let short = &sig[..sig.len() - 1];
        match edit {
            "whole" => token.to_owned(),
            "pad" => format!("{token}="),
            "cut" => token[..token.len() - 1].to_owned(),
            "upper" => js_compat::text::to_upper_case(token),
            "before" => format!(" {token}"),
            "after" => format!("{token} "),
            "space" => format!("{id}. {sig}"),
            "dot" => format!(".{token}"),
            "flip" => format!("{id}.{short}{}", if sig.ends_with('A') { 'B' } else { 'A' }),
            "last" => format!("{id}.{short}{}", char::from(sig.as_bytes()[42] + 1)),
            "zeros" => format!("{id}.{}", "A".repeat(43)),
            "other" => format!("x{token}"),
            "nosig" => format!("{id}."),
            "noid" => format!(".{sig}"),
            "short" => format!("{id}.short"),
            "wide" => format!("{id}.{}a", "é".repeat(21)),
            "bare" => id.to_owned(),
            other => format!("unknown edit {other}"),
        }
    }

    #[test]
    fn as_typescript() {
        let lines = include_str!("../tests/fixtures/shared-lib-63-tokens.jsonl");
        let (mut minted, mut good) = (0, 0);
        for line in lines.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let key = UnsubscribeKey::from_env(|name| match name {
                "SUPABASE_SECRET_KEY" => case["env"][0].as_str(),
                "CRON_SECRET" => case["env"][1].as_str(),
                _ => None,
            });
            let id = case["id"].as_str().unwrap();
            let token = key.as_ref().and_then(|key| key.mint(id));
            let Some(edit) = case["edit"].as_str() else {
                assert_eq!(
                    token.as_deref().map(sha).as_deref(),
                    case["sha"].as_str(),
                    "{line}"
                );
                minted += usize::from(token.is_some());
                continue;
            };
            let text = edited(edit, id, &token.unwrap());
            let got = key.as_ref().unwrap().verify(&text);
            assert_eq!(got, case["out"].as_str(), "{line}");
            good += usize::from(got.is_some());
        }
        assert!(minted > 80 && good >= minted, "{minted} {good}");
    }

    #[test]
    fn no_secret_no_token() {
        assert!(UnsubscribeKey::from_env(|_| None).is_none());
        assert!(UnsubscribeKey::from_env(|_| Some("")).is_none());
        let key = UnsubscribeKey::from_env(|_| Some("made up")).unwrap();
        for bad in ["", ".", "x", "x.", ".x"] {
            assert_eq!(key.verify(bad), None, "{bad:?}");
        }
        assert_eq!(format!("{key:?}"), "UnsubscribeKey");
    }

    /// Another purpose under the same secret signs otherwise.
    #[test]
    fn a_key_for_one_purpose() {
        let sign = |salt: &[u8], info: &[u8]| {
            let mac = derived_key(b"one", salt, info).unwrap();
            encode_url(&mac.chain_update("p1").finalize().into_bytes())
        };
        let ours = UnsubscribeKey::from_env(|_| Some("one")).unwrap();
        let theirs = sign(b"eno-oauth-v1", b"partner-api-access-token");
        assert_eq!(ours.verify(&format!("p1.{theirs}")), None);
        let same = sign(b"eno-unsub-v1", b"email-unsubscribe");
        assert_eq!(ours.verify(&format!("p1.{same}")), Some("p1"));
    }
}
