//! `src/lib/auth/google-oauth.ts`; unit `shared:lib/auth#2`, note `shared-lib_auth-2.md`.
//!
//! Google sign-in with our own client, so that Google's screen names our own address. Every way out of it lets the caller fall back to
//! Supabase's sign-in, which works without our brand on it.

#![warn(unused, clippy::all, clippy::todo)]

use std::{fmt, time::Duration};

use axum::http::{HeaderMap, header::HOST};
use eno_core::cx::Config;
use eno_fetch::{Bounds, Call, Failure, Fetch};
use eno_guard::Secret;
use eno_session::auth_origin::{is_loopback_host, loopback_origin};
use js_compat::{
    text::{to_lower_case, trim, utf16_truncate},
    url::stringify_query,
};
use sha2::{Digest, Sha256};
use url::Url;

use crate::{
    facebook::unquoted,
    facebook_connect::{FORM, hex, pkce_challenge, random_text, setting},
};

const AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
/// TypeScript has no bound (decision 7).
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(10), 1 << 20);
const APP_URL: &str = "https://eno.vn";
/// Each is registered with Google by itself.
const HOSTS: [&str; 4] = ["eno.vn", "www.eno.vn", "eno.forum", "www.eno.forum"];

/// Long enough to pick an account, short enough that a leaked transaction is stale.
pub const TX_TTL_SECONDS: i64 = 10 * 60;

/// What the transaction's httpOnly cookie is made of.
#[derive(Clone, PartialEq, Eq)]
pub struct Transaction {
    /// Google sends it back; it must be the cookie's.
    pub state: String,
    /// For Supabase, which hashes it and compares that with the token.
    pub nonce_raw: String,
    /// For Google.
    pub nonce_hash: String,
    pub code_verifier: String,
    pub code_challenge: String,
}

/// Its secret must not reach a log.
impl fmt::Debug for Transaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transaction").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExchangeFailure {
    NotConfigured,
    /// Something is configured wrongly.
    HttpError,
    NoIdToken,
    /// It may work the next time.
    Network,
}

#[derive(Clone)]
pub struct GoogleOauth {
    client_id: Option<String>,
    client_secret: Option<String>,
    fetch: Fetch,
    /// [`TOKEN`], but for a test.
    token_url: String,
}

/// It holds a secret, which must not reach a log.
impl fmt::Debug for GoogleOauth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GoogleOauth").finish_non_exhaustive()
    }
}

impl GoogleOauth {
    /// Reads `NEXT_PUBLIC_GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET`. `fetch`: the client for the internet.
    #[must_use]
    pub fn new(config: &Config, fetch: Fetch) -> Self {
        Self {
            client_id: setting(config, "NEXT_PUBLIC_GOOGLE_CLIENT_ID"),
            client_secret: setting(config, "GOOGLE_CLIENT_SECRET"),
            fetch,
            token_url: TOKEN.to_owned(),
        }
    }

    /// If not, the callers fall back.
    #[must_use]
    pub fn configured(&self) -> bool {
        self.client_id.is_some() && self.client_secret.is_some()
    }

    /// Google's screen. None without a client id.
    #[must_use]
    pub fn authorize_url(&self, tx: &Transaction, origin: &str) -> Option<String> {
        let query = stringify_query(&[
            ("client_id", self.client_id.as_deref()?),
            ("redirect_uri", &redirect_uri(origin)),
            ("response_type", "code"),
            ("scope", "openid email profile"),
            ("state", &tx.state),
            ("nonce", &tx.nonce_hash),
            ("code_challenge", &tx.code_challenge),
            ("code_challenge_method", "S256"),
            // Never a remembered account behind the visitor's back.
            ("prompt", "select_account"),
            // No refresh token: Supabase owns the session from here.
            ("access_type", "online"),
        ]);
        Some(format!("{AUTHORIZE}?{query}"))
    }

    /// The ID token for the code of the callback. ⛔ Logs nothing: Google's error can repeat what was sent, the client secret included.
    pub async fn exchange(
        &self,
        code: &str,
        origin: &str,
        verifier: &str,
    ) -> Result<String, ExchangeFailure> {
        let (Some(id), Some(secret)) = (&self.client_id, &self.client_secret) else {
            return Err(ExchangeFailure::NotConfigured);
        };
        let body = stringify_query(&[
            ("client_id", id.as_str()),
            ("client_secret", secret),
            ("code", code),
            ("grant_type", "authorization_code"),
            ("code_verifier", verifier),
            // Google compares it with the one of the first step.
            ("redirect_uri", &redirect_uri(origin)),
        ]);
        let call = Call::post(&self.token_url).body(FORM, body);
        let reply = self.fetch.send(call, BOUNDS).await;
        let reply = reply.map_err(|_| ExchangeFailure::Network)?;
        if !reply.ok() {
            return Err(ExchangeFailure::HttpError);
        }
        let body = reply.json().await.map_err(|failure| match failure {
            Failure::Timeout => ExchangeFailure::Network,
            _ => ExchangeFailure::NoIdToken,
        })?;
        let token = body.get("id_token").and_then(|token| token.as_str());
        let token = token.filter(|token| !token.is_empty());
        token.map(str::to_owned).ok_or(ExchangeFailure::NoIdToken)
    }
}

/// The origin that every address of a sign-in must agree on.
///
/// ⛔ The visitor's own host, because the transaction's cookie belongs to that host alone; and only one from a list, because the visitor
/// writes the `Host` header. Whole names, never endings.
#[derive(Clone, Debug)]
pub struct AuthOrigin {
    development: bool,
    local: bool,
    extra: Vec<String>,
    configured: String,
}

impl AuthOrigin {
    /// Reads `NODE_ENV`, `LOCAL_AUTH`, `AUTH_EXTRA_HOSTS` and `NEXT_PUBLIC_APP_URL`.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        let development = config.get("NODE_ENV") == Some("development");
        let extra = config.get("AUTH_EXTRA_HOSTS").unwrap_or_default();
        let app_url = unquoted(config.get("NEXT_PUBLIC_APP_URL").unwrap_or(APP_URL));
        Self {
            development,
            local: development || config.get("LOCAL_AUTH") == Some("1"),
            extra: extra
                .split(',')
                .map(|host| to_lower_case(trim(host)))
                .filter(|host| !host.is_empty())
                .collect(),
            configured: origin(app_url).unwrap_or_else(|| APP_URL.to_owned()),
        }
    }

    #[must_use]
    pub fn canonical(&self, headers: &HeaderMap, request_url: &str) -> String {
        let host = headers.get(HOST).and_then(|host| host.to_str().ok());
        let host = host.map(to_lower_case).unwrap_or_default();
        // Only a host of this machine: a flag that went live by mistake still leads nobody away.
        if self.local && is_loopback_host(Some(&host)) {
            return loopback_origin(&host);
        }
        if self.development
            && let Some(origin) = origin(request_url)
        {
            return origin;
        }
        if HOSTS.contains(&host.as_str()) || self.extra.contains(&host) {
            return format!("https://{host}");
        }
        self.configured.clone()
    }
}

/// `new URL(address).origin`; None where that throws.
fn origin(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    Some(url.origin().ascii_serialization())
}

fn redirect_uri(origin: &str) -> String {
    format!("{origin}/auth/google/callback")
}

pub fn new_transaction() -> Result<Transaction, getrandom::Error> {
    let nonce_raw = random_text::<32>()?;
    let code_verifier = random_text::<64>()?;
    Ok(Transaction {
        state: random_text::<32>()?,
        // ⚠️ Hexadecimal, as GoTrue writes the hash it compares with.
        nonce_hash: sha256_hex(&nonce_raw),
        nonce_raw,
        code_challenge: pkce_challenge(&code_verifier),
        code_verifier,
    })
}

pub(crate) fn sha256_hex(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

/// One cookie for each transaction: two tabs never overwrite each other. The whole state must still match what is inside.
#[must_use]
pub fn tx_cookie_name(state: &str) -> String {
    format!("eno_g_{}", utf16_truncate(state, 12))
}

/// In constant time. Nothing matches nothing.
#[must_use]
pub fn state_matches(a: Option<&str>, b: Option<&str>) -> bool {
    let (Some(a), Some(b)) = (a.and_then(Secret::new), b) else {
        return false;
    };
    a.is(b.as_bytes())
}

#[cfg(test)]
#[path = "google_oauth_tests.rs"]
mod tests;
