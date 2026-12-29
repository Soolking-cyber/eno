//! `src/lib/auth/handoff.ts`; unit `shared:lib/auth#2`, note `shared-lib_auth-2.md`.
//!
//! Google sign-in for an app whose built-in browser Google refuses. The app opens a hand-off and keeps its PKCE verifier; the visitor signs
//! in with a real browser, whose callback parks Google's code here; that browser shows a short pair, and the app gets the code for it.
//!
//! ⛔ [`Handoff::state`] can never return the code: its query does not name the column. ⛔ The nonce alone never yields a pair: it rides in
//! addresses, so [`Handoff::consent`] wants the secret that only the browser that signed in has in its cookie. Never take that secret from a request body.
//!
//! The rules of each step are in `scripts/rust-login-sign-in-helpers.sql`: the service's login has no right on the table.

#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use eno_core::cx::{Config, Error};
use eno_db::{Db, DbError, DbTime, sqlx};
use hmac::{Hmac, KeyInit, Mac};
use js_compat::text::to_upper_case;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Sha256;
use time::{Duration, OffsetDateTime};

use crate::{
    facebook_connect::{hex, is_word, random_text},
    google_oauth::sha256_hex,
};

pub const HANDOFF_TTL_MS: i64 = 15 * 60_000;
/// In the app.
pub const HANDOFF_COOKIE: &str = "eno_handoff";
/// The key of the pairs: `handoffPairKey()` of the TypeScript, 64 hexadecimal digits. `infra/vn-node/rs/eno-rs-keys.py` writes it.
pub const HANDOFF_PAIR_KEY: &str = "ENO_RS_HANDOFF_PAIR_KEY";
/// Without the letters and digits that look alike (B8 S5 Z2 G6 I1 O0), because one screen is read and typed into another. Each once.
const ALPHABET: [u8; 24] = *b"ACDEFHJKLMNPQRTUVWXY3479";
const PAIR_LEN: usize = 6;

/// What a pair was good for.
#[derive(Clone, PartialEq, Eq)]
pub enum Redeem {
    /// Google's code. The same pair gives it again: an answer can get lost, and Supabase takes the code only once.
    Code(String),
    Wrong,
    /// No guess left: the browser must show a new pair.
    Exhausted,
    Expired,
    Gone,
}

/// Never the code.
impl fmt::Debug for Redeem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Code(_) => "Code",
            Self::Wrong => "Wrong",
            Self::Exhausted => "Exhausted",
            Self::Expired => "Expired",
            Self::Gone => "Gone",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandoffState {
    Pending,
    AwaitingConsent,
    AwaitingPair,
    /// The table allows it; nothing writes it.
    Claimed,
    Void,
    Gone,
}

#[derive(Clone)]
pub struct Handoff {
    db: Db,
    key: Option<Hmac<Sha256>>,
}

/// It holds a secret, which must not reach a log.
impl fmt::Debug for Handoff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handoff").finish_non_exhaustive()
    }
}

/// So far from now, by our own clock.
fn after(millis: i64) -> OffsetDateTime {
    DbTime::now().as_utc() + Duration::milliseconds(millis)
}

/// Whatever is written here goes on to its end when the visitor leaves.
impl Handoff {
    /// Reads [`HANDOFF_PAIR_KEY`].
    #[must_use]
    pub fn new(db: Db, config: &Config) -> Self {
        let key = config.get(HANDOFF_PAIR_KEY).and_then(pair_key);
        Self { db, key }
    }

    /// Whether pairs can be made and read with these settings.
    #[must_use]
    pub fn is_key(config: &Config) -> bool {
        config
            .get(HANDOFF_PAIR_KEY)
            .is_some_and(|key| pair_key(key).is_some())
    }

    /// With the nonce in it, so that a pair seen on one hand-off is worth nothing on another. ⛔ Without a key it is an error, never a
    /// plain hash: all pairs could be tried on a copy of the table.
    fn pair_hmac(&self, nonce_hash: &str, pair: &str) -> Result<String, Error> {
        let Some(mut mac) = self.key.clone() else {
            return Err(Error::Other(format!(
                "handoff: {HANDOFF_PAIR_KEY} is no key"
            )));
        };
        mac.update(format!("{nonce_hash}:{}", normalize_pair(pair)).as_bytes());
        Ok(hex(&mac.finalize().into_bytes()))
    }

    /// From the app: `url` is where the browser will go. A row that somebody has signed in for stays as it is: an honest retry has a nonce of
    /// its own.
    pub async fn open(&self, nonce: &str, url: &str) -> Result<(), Error> {
        let (nonce, url) = (nonce_hash(nonce), url.to_owned());
        self.step(async move |db| {
            let open = sqlx::query("SELECT handoff_open($1, $2)");
            open.bind(nonce).bind(url).execute(db.one_write()).await?;
            Ok(())
        })
        .await
    }

    /// One write, to its end.
    async fn step<T, F>(&self, write: impl FnOnce(Db) -> F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, DbError>> + Send + 'static,
    {
        Ok(self.db.run_to_end(write(self.db.clone())).await?)
    }

    /// For the browser, which has no cookie yet. Only while nobody has signed in.
    pub async fn auth_url(&self, nonce: &str) -> Result<Option<String>, Error> {
        let url = sqlx::query_scalar("SELECT handoff_url($1)").bind(nonce_hash(nonce));
        Ok(url.fetch_one(&self.db).await.map_err(DbError::from)?)
    }

    /// Keeps Google's code and ties the hand-off to the browser that brought it: `secret` goes into that browser's httpOnly cookie, and only
    /// its hash is stored. False if there is nothing to park at; a second callback changes nothing.
    pub async fn park(&self, nonce: &str, code: &str, secret: &str) -> Result<bool, Error> {
        let db = self.db.clone();
        let (nonce, code, browser) = (nonce_hash(nonce), code.to_owned(), browser_hash(secret));
        let work = async move {
            let park = sqlx::query(
                "UPDATE public.auth_handoff \
                 SET code = $1, state = 'awaiting_consent', expires_at = $2, browser_hash = $3 \
                 WHERE nonce_hash = $4 AND state = 'pending' AND expires_at > now()",
            );
            let park = park.bind(code).bind(after(HANDOFF_TTL_MS)).bind(browser);
            let done = park.bind(nonce).execute(db.one_write()).await?;
            Ok::<_, DbError>(done.rows_affected() > 0)
        };
        Ok(self.db.run_to_end(work).await?)
    }

    /// The visitor said, in the browser that signed in, that they started this. The pair is returned this once, for that browser's screen:
    /// ⚠️ never in an address, a redirect or a log. None if `secret` is not that browser's or a pair is alive; one that has ended is
    /// replaced.
    pub async fn consent(&self, nonce: &str, secret: &str) -> Result<Option<String>, Error> {
        let pair = new_pair().map_err(|error| Error::Other(error.to_string()))?;
        let nonce = nonce_hash(nonce);
        let hmac = self.pair_hmac(&nonce, &pair)?;
        let browser = browser_hash(secret);
        let shown = self.step(async move |db| {
            let mint = sqlx::query_scalar("SELECT handoff_consent($1, $2, $3)");
            let mint = mint.bind(nonce).bind(browser).bind(hmac);
            Ok(mint.fetch_one(db.one_write()).await?)
        });
        let shown: bool = shown.await?;
        Ok(shown.then_some(pair))
    }

    /// The visitor said it was not them. Only from the browser that signed in: anybody with the nonce could otherwise end a sign-in.
    pub async fn void(&self, nonce: &str, secret: &str) -> Result<(), Error> {
        let (nonce, browser) = (nonce_hash(nonce), browser_hash(secret));
        self.step(async move |db| {
            let void = sqlx::query("SELECT handoff_void($1, $2)");
            void.bind(nonce)
                .bind(browser)
                .execute(db.one_write())
                .await?;
            Ok(())
        })
        .await
    }

    /// What the app asks again and again.
    pub async fn state(&self, nonce: &str) -> Result<HandoffState, Error> {
        let state = sqlx::query_scalar("SELECT handoff_state($1)").bind(nonce_hash(nonce));
        let state: Option<String> = state.fetch_one(&self.db).await.map_err(DbError::from)?;
        Ok(match state {
            None => HandoffState::Gone,
            Some(state) => serde_json::from_value(Value::String(state))?,
        })
    }

    /// The code for the pair the visitor typed. The database compares the two under the lock of the row, so of many guesses at once each
    /// counts, and gives the code for the right one alone.
    pub async fn redeem(&self, nonce: &str, pair: &str) -> Result<Redeem, Error> {
        let hashed = nonce_hash(nonce);
        let hmac = match self.pair_hmac(&hashed, pair) {
            Ok(hmac) => hmac,
            // Without a key only a pair that is waiting is an error.
            Err(error) => {
                return match self.state(nonce).await? {
                    HandoffState::AwaitingPair => Err(error),
                    _ => Ok(Redeem::Gone),
                };
            }
        };
        let answer = self.step(async move |db| {
            let redeem = sqlx::query_as("SELECT outcome, code FROM handoff_redeem($1, $2)");
            let redeem = redeem.bind(hashed).bind(hmac);
            Ok(redeem.fetch_one(db.one_write()).await?)
        });
        let answer: (String, Option<String>) = answer.await?;
        Ok(match (&*answer.0, answer.1) {
            ("ok", Some(code)) => Redeem::Code(code),
            ("wrong", _) => Redeem::Wrong,
            ("exhausted", _) => Redeem::Exhausted,
            ("expired", _) => Redeem::Expired,
            _ => Redeem::Gone,
        })
    }
}

fn pair_key(text: &str) -> Option<Hmac<Sha256>> {
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |at: usize| u8::from_str_radix(text.get(at..at + 2)?, 16).ok();
    let key: Option<Vec<u8>> = (0..64).step_by(2).map(byte).collect();
    Hmac::new_from_slice(&key?).ok()
}

fn new_pair() -> Result<String, getrandom::Error> {
    // Bytes from here on would make the first letters likelier.
    const LIMIT: usize = 256 - 256 % ALPHABET.len();
    let mut pair = String::new();
    loop {
        let mut bytes = [0; PAIR_LEN * 2];
        getrandom::fill(&mut bytes)?;
        for byte in bytes.map(usize::from) {
            if byte < LIMIT {
                pair.push(char::from(ALPHABET[byte % ALPHABET.len()]));
            }
            if pair.len() == PAIR_LEN {
                return Ok(pair);
            }
        }
    }
}

/// Reads what a person types for what they saw.
fn normalize_pair(raw: &str) -> String {
    let typed = to_upper_case(raw);
    let known = typed.chars().filter(char::is_ascii_alphanumeric);
    // `toUpperCase` leaves no small letter of ASCII.
    known
        .map(|c| match c {
            'B' => '8',
            'S' => '5',
            'Z' => '2',
            'G' => '6',
            'I' => '1',
            'O' => '0',
            other => other,
        })
        .collect()
}

#[must_use]
pub fn nonce_hash(n: &str) -> String {
    sha256_hex(n)
}

fn browser_hash(secret: &str) -> String {
    sha256_hex(&format!("br:{secret}"))
}

/// The browser's cookie. ⚠️ One for each hand-off, so that no callback overwrites that of a sign-in under way.
/// Of the hash, because any script can read a cookie's name.
#[must_use]
pub fn browser_cookie_name(n: &str) -> String {
    let hash = nonce_hash(n);
    format!("eno_handoff_br_{}", hash.get(..12).unwrap_or(&hash))
}

/// Also for the browser's secret, which has the same shape.
#[must_use]
pub fn is_nonce(s: &str) -> bool {
    (40..=90).contains(&s.len()) && is_word(s)
}

/// For the browser that signed in, as an httpOnly cookie.
pub fn new_browser_secret() -> Result<String, getrandom::Error> {
    random_text::<32>()
}

#[cfg(test)]
#[path = "handoff_tests.rs"]
mod tests;
