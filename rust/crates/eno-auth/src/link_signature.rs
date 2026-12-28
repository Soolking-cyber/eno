//! `src/lib/auth/link-signature.ts`: the signature on the link of our own sign-in mail. A link counts because we sent it.

use eno_base::unsubscribe_token::derived_key;
use eno_core::cx::Config;
use eno_guard::Secret;
use hmac::{Hmac, Mac};
use js_compat::base64::encode_url;
use sha2::Sha256;

/// Without `SUPABASE_SECRET_KEY` nothing signs and nothing passes.
#[derive(Clone)]
pub struct LinkKey(Option<Hmac<Sha256>>);

/// A secret: never in a log.
impl std::fmt::Debug for LinkKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LinkKey")
    }
}

impl LinkKey {
    #[must_use]
    pub fn new(config: &Config) -> Self {
        let secret = config.get("SUPABASE_SECRET_KEY");
        let secret = secret.filter(|secret| !secret.is_empty());
        Self(secret.and_then(|secret| {
            derived_key(
                secret.as_bytes(),
                b"eno-signin-link-v1",
                b"email-sign-in-link",
            )
        }))
    }

    /// `signSignInLink`
    #[must_use]
    pub fn sign(&self, token_hash: &str, kind: &str) -> Option<String> {
        let key = self.0.clone()?;
        if token_hash.is_empty() || kind.is_empty() {
            return None;
        }
        let mac = key.chain_update(kind).chain_update("\n");
        Some(encode_url(
            &mac.chain_update(token_hash).finalize().into_bytes(),
        ))
    }

    /// `signInLinkIsOurs`: to the letter.
    #[must_use]
    pub fn is_ours(&self, token_hash: &str, kind: &str, signature: Option<&str>) -> bool {
        let ours = self.sign(token_hash, kind);
        let ours = ours.as_deref().and_then(Secret::new);
        ours.zip(signature)
            .is_some_and(|(ours, given)| ours.is(given.as_bytes()))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const TEST_KEY: (&str, &str) = ("SUPABASE_SECRET_KEY", "test-secret");

    pub(crate) fn key(secret: Option<&str>) -> LinkKey {
        let set = secret.map(|secret| (TEST_KEY.0.to_owned(), secret.to_owned()));
        LinkKey::new(&Config::new(set))
    }

    /// Made with `signSignInLink` for the same key.
    #[test]
    fn the_signatures_of_typescript() {
        let key = key(Some(TEST_KEY.1));
        let long = "a".repeat(56);
        for (kind, hash, signature) in [
            (
                "magiclink",
                &*long,
                "zn9fC6co8Fsbpb09ro29h9kAQ_Ew2NU_6pKpmtdIErc",
            ),
            ("signup", "é", "4Al-2VMLo9y7UlAmcPVwt45loElc7sOQYLqoWx5HSuU"),
            ("email", "h", "kB7lw_6e_l_oEcSkH-THauMFtnTJQI43PNp4a-MMd0E"),
        ] {
            assert_eq!(key.sign(hash, kind).as_deref(), Some(signature));
            assert!(key.is_ours(hash, kind, Some(signature)));
            let cut = &signature[1..];
            for other in [None, Some(""), Some("x"), Some(cut)] {
                assert!(!key.is_ours(hash, kind, other), "{other:?}");
            }
            assert!(!key.is_ours("b", kind, Some(signature)));
            assert!(!key.is_ours(hash, "other", Some(signature)));
        }
    }

    #[test]
    fn without_a_key_nothing_signs_and_nothing_passes() {
        for key in [key(None), key(Some(""))] {
            assert_eq!(key.sign("h", "email"), None);
            assert!(!key.is_ours("h", "email", Some("")));
        }
        assert_eq!(key(Some("k")).sign("", "email"), None);
        assert_eq!(key(Some("k")).sign("h", ""), None);
    }
}
