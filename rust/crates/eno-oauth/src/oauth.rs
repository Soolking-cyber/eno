//! `src/lib/api/oauth.ts`: the access tokens of the partner API and the MCP server, signed by us and good for an hour.
//!
//! The keys are those that Next derives from a secret of the site, which this service never gets: `infra/vn-node/rs/eno-rs-keys.py` writes them
//! into its settings. So a token of one app is good in the other.
#![warn(unused, clippy::all)]

use std::fmt;

use eno_core::cx::Config;
use eno_guard::Secret;
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use indexmap::IndexSet;
use js_compat::{
    base64::{decode_lenient, encode_url},
    json,
    text::is_space,
    value::{to_text, truthy},
};
use serde::Serialize;
use serde_json::Value;
use sha2::Sha256;
use uuid::Uuid;

pub const TOKEN_TTL_SECONDS: i64 = 3600;

/// The limits of the token endpoint, which `/auth.md` prints. Far tighter than those of the API: here somebody could guess keys.
pub const TOKEN_RATE_PER_IP: i64 = 30;
pub const TOKEN_RATE_PER_CLIENT: i64 = 60;
pub const TOKEN_RATE_WINDOW_SEC: i64 = 60;

/// What a route of `/api/v1` can ask for. The documents for agents print this list, so a scope no route checks does not belong here.
pub const OAUTH_SCOPES: [&str; 5] = [
    "listings:read",
    "listings:write",
    "analytics:read",
    "media:write",
    "ads:write",
];

/// Only a person's sign-in can grant these, and only the MCP server asks for them: never in a document of the REST API, never of an API
/// key, never granted unless the app names them.
pub const MESSAGING_SCOPES: [&str; 2] = ["messages:read", "messages:write"];

/// [`OAUTH_SCOPES`], then [`MESSAGING_SCOPES`].
pub const SIGN_IN_SCOPES: [&str; 7] = {
    let [a, b, c, d, e] = OAUTH_SCOPES;
    let [f, g] = MESSAGING_SCOPES;
    [a, b, c, d, e, f, g]
};

/// Signs access tokens.
pub const ACCESS_KEY: &str = "ENO_RS_ACCESS_TOKEN_KEY";
/// Seals consent tickets and codes.
pub const GRANT_KEY: &str = "ENO_RS_GRANT_KEY";

/// Who issues tokens and grants, and the keys for it. One for the service, made at its start.
pub struct OAuth {
    issuer: String,
    mcp_resource: String,
    keys: Option<Keys>,
}

/// Two keys from one secret, so that nothing signed for one purpose passes for the other.
struct Keys {
    access: Hmac<Sha256>,
    grant: Hmac<Sha256>,
}

/// Its keys must not reach a log.
impl fmt::Debug for OAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuth")
            .field("issuer", &self.issuer)
            .field("can_sign", &self.can_sign())
            .finish_non_exhaustive()
    }
}

/// What a new token says. `aud` is the one server it is for: set on the tokens of a sign-in, not on those for an API key.
#[derive(Clone, Debug)]
pub struct AccessClaims {
    pub key_id: String,
    /// Empty for a grant of a person without a shop.
    pub seller_id: String,
    pub profile_id: String,
    pub scopes: Vec<String>,
    pub aud: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedToken {
    pub key_id: String,
    /// Empty for a grant of a person without a shop.
    pub seller_id: String,
    pub profile_id: String,
    pub scopes: IndexSet<String>,
    pub aud: Option<String>,
}

#[derive(Serialize)]
struct Payload<'a> {
    iss: &'a str,
    sub: &'a str,
    sid: &'a str,
    pid: &'a str,
    scope: String,
    iat: i64,
    exp: i64,
    jti: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    aud: Option<&'a str>,
}

impl OAuth {
    /// `issuer`: `https://eno.vn`. `ikm`: the secret; without one nothing can be signed or verified.
    #[must_use]
    pub fn new(issuer: &str, ikm: Option<&[u8]>) -> Self {
        let issuer = issuer.trim_end_matches('/');
        Self {
            issuer: issuer.to_owned(),
            mcp_resource: format!("{issuer}/api/mcp"),
            keys: ikm.filter(|ikm| !ikm.is_empty()).and_then(|ikm| {
                Some(Keys {
                    access: hmac(&derive(ikm, "partner-api-access-token")?)?,
                    grant: hmac(&derive(ikm, "authorization-grant")?)?,
                })
            }),
        }
    }

    /// The two settings as the server's script writes them. For tests: the service itself has no such secret.
    #[must_use]
    pub fn settings_from(ikm: &str) -> [(&'static str, String); 2] {
        let key = |purpose| derive(ikm.as_bytes(), purpose).unwrap_or_default();
        [
            (ACCESS_KEY, hex(&key("partner-api-access-token"))),
            (GRANT_KEY, hex(&key("authorization-grant"))),
        ]
    }

    /// Without `NEXT_PUBLIC_APP_URL` the service must not start: it would not know its own name.
    pub fn from_config(config: &Config) -> Result<Self, String> {
        let issuer = config.get("NEXT_PUBLIC_APP_URL");
        let key = |name| match config.get(name) {
            None => Ok(None),
            Some(key) => read_key(key).map(Some).ok_or(format!("{name} is no key")),
        };
        let keys = key(ACCESS_KEY)?.zip(key(GRANT_KEY)?);
        Ok(Self {
            keys: keys.map(|(access, grant)| Keys { access, grant }),
            ..Self::new(issuer.ok_or("NEXT_PUBLIC_APP_URL is not set")?, None)
        })
    }

    /// The `iss` of every token. The documents for agents must print exactly this.
    #[must_use]
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The MCP server a sign-in is for: the `aud` of its tokens.
    #[must_use]
    pub fn mcp_resource(&self) -> &str {
        &self.mcp_resource
    }

    /// Asked before a code or a refresh token is spent: without a key it could not be replaced.
    #[must_use]
    pub fn can_sign(&self) -> bool {
        self.keys.is_some()
    }

    pub(crate) fn grant_key(&self) -> Option<&Hmac<Sha256>> {
        self.keys.as_ref().map(|keys| &keys.grant)
    }

    /// `now` in seconds. `None` without a key.
    #[must_use]
    pub fn issue_access_token(&self, claims: &AccessClaims, now: i64) -> Option<String> {
        self.access_token(claims, now, random_uuid())
    }

    fn access_token(&self, claims: &AccessClaims, now: i64, jti: Uuid) -> Option<String> {
        let key = &self.keys.as_ref()?.access;
        let payload = Payload {
            iss: &self.issuer,
            sub: &claims.key_id,
            sid: &claims.seller_id,
            pid: &claims.profile_id,
            scope: claims.scopes.join(" "),
            iat: now,
            exp: now + TOKEN_TTL_SECONDS,
            jti,
            aud: claims.aud.as_deref().filter(|aud| !aud.is_empty()),
        };
        let payload = json::stringify(&payload).ok()?;
        let data = format!(
            "{}.{}",
            encode_url(br#"{"alg":"HS256","typ":"JWT"}"#),
            encode_url(payload.as_bytes())
        );
        let signature = sign(key, &data);
        Some(format!("{data}.{signature}"))
    }

    /// `None` for whatever is not a living token of ours. The header is not read: a token cannot choose how it is checked.
    #[must_use]
    pub fn verify_access_token(&self, token: &str, now: i64) -> Option<VerifiedToken> {
        let key = &self.keys.as_ref()?.access;
        let (data, signature) = token.rsplit_once('.')?;
        let (_, payload) = data.split_once('.')?;
        if payload.contains('.') || !same(&sign(key, data), signature) {
            return None;
        }
        let claims = read_claims(payload)?;
        if claims.get("iss")?.as_str()? != self.issuer || !lives(&claims, now)? {
            return None;
        }
        let text = |name: &str| claims.get(name)?.as_str().map(str::to_owned);
        let scope = claims.get("scope").filter(|scope| truthy(Some(scope)));
        let scope = scope.map_or_else(String::new, |scope| to_text(Some(scope)));
        Some(VerifiedToken {
            key_id: text("sub")?,
            seller_id: text("sid")?,
            profile_id: text("pid")?,
            scopes: words(&scope).map(str::to_owned).collect(),
            aud: text("aud"),
        })
    }
}

/// Whether a bearer value is one of these tokens rather than an API key. Says nothing about its worth.
#[must_use]
pub fn looks_like_access_token(raw: &str) -> bool {
    raw.split('.').count() == 3 && !raw.contains(' ')
}

/// HKDF with SHA-256. It cannot fail with 32 bytes.
fn derive(ikm: &[u8], purpose: &str) -> Option<[u8; 32]> {
    let mut key = [0; 32];
    let made = Hkdf::<Sha256>::new(Some(b"eno-oauth-v1"), ikm).expand(purpose.as_bytes(), &mut key);
    made.ok().map(|()| key)
}

fn hmac(key: &[u8]) -> Option<Hmac<Sha256>> {
    Hmac::new_from_slice(key).ok()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// 32 bytes in 64 hexadecimal digits.
fn read_key(text: &str) -> Option<Hmac<Sha256>> {
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |at: usize| u8::from_str_radix(text.get(at..at + 2)?, 16).ok();
    let key: Option<Vec<u8>> = (0..64).step_by(2).map(byte).collect();
    hmac(&key?)
}

pub(crate) fn sign(key: &Hmac<Sha256>, text: &str) -> String {
    let mut mac = key.clone();
    mac.update(text.as_bytes());
    encode_url(&mac.finalize().into_bytes())
}

/// Compares as text, in constant time: a signature in another spelling is another one.
pub(crate) fn same(expected: &str, given: &str) -> bool {
    Secret::new(expected).is_some_and(|expected| expected.is(given.as_bytes()))
}

/// The JSON of a payload whose signature was right.
pub(crate) fn read_claims(payload: &str) -> Option<Value> {
    json::parse(&String::from_utf8_lossy(&decode_lenient(payload))).ok()
}

/// `exp > now`. `None` when `exp` is no number.
pub(crate) fn lives(claims: &Value, now: i64) -> Option<bool> {
    #[allow(clippy::cast_precision_loss)] // a time in seconds is far below 2^53
    let now = now as f64;
    Some(claims.get("exp")?.as_f64()? > now)
}

/// `text.split(/\s+/).filter(Boolean)`
pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(is_space).filter(|word| !word.is_empty())
}

/// From the system. Waits in the moments after a machine starts, before it has any: a guessable value must never leave here.
pub(crate) fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    while getrandom::fill(&mut bytes).is_err() {}
    bytes
}

/// `crypto.randomUUID()`
pub(crate) fn random_uuid() -> Uuid {
    uuid::Builder::from_random_bytes(random()).into_uuid()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde::Deserialize;
    use serde_json::json;
    use sha2::Digest as _;

    use super::*;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Issue {
        key_id: String,
        seller_id: String,
        profile_id: String,
        scopes: Vec<String>,
        aud: Option<String>,
        now: i64,
    }

    fn config(values: &[(&str, &str)]) -> Config {
        Config::new(values.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())))
    }

    fn verified(oauth: &OAuth, token: &str, now: i64) -> Value {
        oauth.verify_access_token(token, now).map_or(Value::Null, |t| {
            json!({ "keyId": t.key_id, "sellerId": t.seller_id, "profileId": t.profile_id, "scopes": t.scopes, "aud": t.aud })
        })
    }

    fn answer(oauth: &OAuth, name: &str, input: Value) -> Value {
        match name {
            "constants" => json!({
                "ttl": TOKEN_TTL_SECONDS, "ip": TOKEN_RATE_PER_IP, "client": TOKEN_RATE_PER_CLIENT, "window": TOKEN_RATE_WINDOW_SEC,
                "issuer": oauth.issuer(), "scopes": OAUTH_SCOPES, "messaging": MESSAGING_SCOPES, "signIn": SIGN_IN_SCOPES,
            }),
            "issue" => {
                let i: Issue = serde_json::from_value(input).unwrap();
                let claims = AccessClaims {
                    key_id: i.key_id,
                    seller_id: i.seller_id,
                    profile_id: i.profile_id,
                    scopes: i.scopes,
                    aud: i.aud,
                };
                let jti = Uuid::from_u128(0x4000_8000_0000_0000_0000);
                let token = oauth.access_token(&claims, i.now, jti).unwrap();
                let digest = Sha256::digest(token);
                json!(
                    digest
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<String>()
                )
            }
            "verify" => {
                let (token, now): (String, i64) = serde_json::from_value(input).unwrap();
                verified(oauth, &token, now)
            }
            "signed" => {
                let (head, payload, now): (String, String, i64) =
                    serde_json::from_value(input).unwrap();
                let data = format!(
                    "{}.{}",
                    encode_url(head.as_bytes()),
                    encode_url(payload.as_bytes())
                );
                let signature = sign(&oauth.keys.as_ref().unwrap().access, &data);
                for forged in ["", "x", &signature[1..], &format!("{signature}=")] {
                    let token = format!("{data}.{forged}");
                    assert_eq!(oauth.verify_access_token(&token, now), None, "{payload}");
                }
                verified(oauth, &format!("{data}.{signature}"), now)
            }
            "looksLike" => json!(looks_like_access_token(input.as_str().unwrap())),
            "grok" => json!(json::stringify(&oauth.grok_client_document()).unwrap()),
            "grokBuild" => json!(json::stringify(&oauth.grok_build_client_document()).unwrap()),
            "identityHost" => {
                let (id, host, back): (String, String, Option<String>) =
                    serde_json::from_value(input).unwrap();
                json!(oauth.consent_identity_host(&id, &host, back.as_deref()))
            }
            other => panic!("{other}"),
        }
    }

    /// Written by the TypeScript: `[function, input, answer]`. No token is kept: of an issued one the SHA-256, of one to verify its two
    /// texts, which are signed here.
    #[test]
    fn the_same_tokens_as_typescript() {
        let [access, grant] = OAuth::settings_from("test-secret-for-oauth-grant");
        let oauth = OAuth::from_config(&config(&[
            ("NEXT_PUBLIC_APP_URL", "https://eno.vn//"),
            (access.0, &access.1),
            (grant.0, &grant.1),
        ]));
        let oauth = oauth.unwrap();
        for line in include_str!("../tests/fixtures/oauth.jsonl").lines() {
            let Value::Array(mut case) = json::parse(line).unwrap() else {
                panic!("{line}")
            };
            let (expected, input) = (case.pop().unwrap(), case.pop().unwrap());
            assert_eq!(
                answer(&oauth, case[0].as_str().unwrap(), input),
                expected,
                "{line}"
            );
        }
    }

    #[test]
    fn the_settings() {
        let site = ("NEXT_PUBLIC_APP_URL", "https://eno.vn");
        let claims = AccessClaims {
            key_id: "k".to_owned(),
            seller_id: String::new(),
            profile_id: "p".to_owned(),
            scopes: vec!["a".to_owned()],
            aud: None,
        };
        let [access, grant] = OAuth::settings_from("another-secret");
        // As in infra/vn-node/rs/test_keys.py.
        let both = [
            "9495afbb4f8db78b62994aec8ba659be44eb7433c0227e99cde4e97e7f24ad3e",
            "7bc08d17d07e3a845b26f7b33674c44fd463f62679cd49139f218e1c18282f23",
        ];
        assert_eq!([&*access.1, &*grant.1], both);
        let (access, grant) = ((access.0, &*access.1), (grant.0, &*grant.1));
        assert!(OAuth::from_config(&config(&[access, grant])).is_err());
        for no_key in ["a", &"g".repeat(64), &format!("{}é", "a".repeat(62))] {
            let error = OAuth::from_config(&config(&[site, access, (GRANT_KEY, no_key)]));
            assert_eq!(error.unwrap_err(), "ENO_RS_GRANT_KEY is no key");
        }

        // One alone is none, and the secrets of the site are not read.
        let secret = ("SUPABASE_SECRET_KEY", "another-secret");
        let bare = OAuth::from_config(&config(&[site, secret, access])).unwrap();
        assert!(!bare.can_sign());
        assert_eq!(bare.issue_access_token(&claims, 1), None);

        let oauth = OAuth::from_config(&config(&[site, access, grant])).unwrap();
        let (one, two) = (
            oauth.issue_access_token(&claims, 1).unwrap(),
            oauth.issue_access_token(&claims, 1).unwrap(),
        );
        assert_ne!(one, two);
        assert!(oauth.verify_access_token(&one, 1).is_some());
        assert_eq!(bare.verify_access_token(&one, 1), None);
        let other = OAuth::new("https://eno.vn", Some(b"another"));
        assert_eq!(other.verify_access_token(&one, 1), None);
        assert_eq!(
            format!("{oauth:?}"),
            r#"OAuth { issuer: "https://eno.vn", can_sign: true, .. }"#
        );
    }
}
