//! `src/lib/auth/handoff.ts`; unit `shared:lib/auth#2`, note `shared-lib_auth-2.md`.
//!
//! Google sign-in for an app whose built-in browser Google refuses. The app opens a hand-off and keeps its PKCE verifier; the visitor signs
//! in with a real browser, whose callback parks Google's code here; that browser shows a short pair, and the app gets the code for it.
//!
//! ⛔ [`Handoff::state`] can never return the code: its query does not name the column. ⛔ The nonce alone never yields a pair: it rides in
//! addresses, so [`Handoff::consent`] wants the secret that only the browser that signed in has in its cookie. Never take that secret from a request body.

#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use eno_core::cx::{Config, Error};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::Secret;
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
/// From the moment the pair is shown: the visitor may have spent ten minutes at Google.
const PAIR_TTL_MS: i64 = 5 * 60_000;
/// In the app.
pub const HANDOFF_COOKIE: &str = "eno_handoff";
/// Guesses for one pair.
const MAX_ATTEMPTS: i16 = 5;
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

fn is_past(moment: Option<OffsetDateTime>) -> bool {
    moment.is_some_and(|moment| DbTime::from(moment).millis() < DbTime::now().millis())
}

/// Whatever is written here goes on to its end when the visitor leaves.
impl Handoff {
    /// Reads `IDENTITY_HASH_PEPPER` or, without it, `SUPABASE_SECRET_KEY`.
    #[must_use]
    pub fn new(db: Db, config: &Config) -> Self {
        let key = config
            .get("IDENTITY_HASH_PEPPER")
            .or_else(|| config.get("SUPABASE_SECRET_KEY"));
        Self {
            db,
            key: key.and_then(|key| Hmac::new_from_slice(key.as_bytes()).ok()),
        }
    }

    /// With the nonce in it, so that a pair seen on one hand-off is worth nothing on another. ⛔ Without a key it is an error, never a
    /// plain hash: all pairs could be tried on a copy of the table.
    fn pair_hmac(&self, nonce_hash: &str, pair: &str) -> Result<String, Error> {
        let Some(mut mac) = self.key.clone() else {
            let why = "handoff: IDENTITY_HASH_PEPPER (or SUPABASE_SECRET_KEY) is required to key the pairing code";
            return Err(Error::Other(why.to_owned()));
        };
        mac.update(format!("{nonce_hash}:{}", normalize_pair(pair)).as_bytes());
        Ok(hex(&mac.finalize().into_bytes()))
    }

    /// From the app: `url` is where the browser will go. Also clears away what has ended.
    pub async fn open(&self, nonce: &str, url: &str) -> Result<(), Error> {
        let (db, nonce, url) = (self.db.clone(), nonce_hash(nonce), url.to_owned());
        let work = async move {
            // Only a row nobody has signed in for may start again: a holder of the nonce could otherwise rewind it. An honest retry has a
            // nonce of its own.
            let put = sqlx::query(
                "INSERT INTO public.auth_handoff (nonce_hash, auth_url, state, created_at, expires_at) \
                 VALUES ($1, $2, 'pending', now(), $3) \
                 ON CONFLICT (nonce_hash) DO UPDATE \
                 SET auth_url = EXCLUDED.auth_url, code = NULL, pair_hmac = NULL, pair_expires = NULL, \
                     browser_hash = NULL, attempts = 0, state = 'pending', created_at = now(), \
                     expires_at = EXCLUDED.expires_at \
                 WHERE public.auth_handoff.state = 'pending'",
            );
            let put = put.bind(nonce).bind(url).bind(after(HANDOFF_TTL_MS));
            put.execute(db.one_write()).await?;
            sqlx::query("DELETE FROM public.auth_handoff WHERE expires_at < now()")
                .execute(db.one_write())
                .await?;
            Ok::<_, DbError>(())
        };
        Ok(self.db.run_to_end(work).await?)
    }

    /// For the browser, which has no cookie yet. Only while nobody has signed in.
    pub async fn auth_url(&self, nonce: &str) -> Result<Option<String>, Error> {
        let url = sqlx::query_scalar(
            "SELECT auth_url FROM public.auth_handoff \
             WHERE nonce_hash = $1 AND state = 'pending' AND expires_at > now()",
        );
        let url = url.bind(nonce_hash(nonce)).fetch_optional(&self.db).await;
        Ok(url.map_err(DbError::from)?)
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
        let (db, browser) = (self.db.clone(), browser_hash(secret));
        let work = async move {
            let mint = sqlx::query(
                "UPDATE public.auth_handoff \
                 SET state = 'awaiting_pair', pair_hmac = $1, pair_expires = $2, attempts = 0 \
                 WHERE nonce_hash = $3 \
                   AND browser_hash IS NOT NULL AND browser_hash = $4 \
                   AND expires_at > now() \
                   AND (state = 'awaiting_consent' \
                        OR (state = 'awaiting_pair' AND (pair_expires IS NULL OR pair_expires < now())))",
            );
            let mint = mint.bind(hmac).bind(after(PAIR_TTL_MS)).bind(nonce);
            let done = mint.bind(browser).execute(db.one_write()).await?;
            Ok::<_, DbError>(done.rows_affected() > 0)
        };
        Ok(self.db.run_to_end(work).await?.then_some(pair))
    }

    /// The visitor said it was not them. Only from the browser that signed in: anybody with the nonce could otherwise end a sign-in.
    pub async fn void(&self, nonce: &str, secret: &str) -> Result<(), Error> {
        let (db, nonce, browser) = (self.db.clone(), nonce_hash(nonce), browser_hash(secret));
        let work = async move {
            sqlx::query(
                "UPDATE public.auth_handoff SET state = 'void', code = NULL, pair_hmac = NULL \
                 WHERE nonce_hash = $1 AND browser_hash IS NOT NULL AND browser_hash = $2",
            )
            .bind(nonce)
            .bind(browser)
            .execute(db.one_write())
            .await?;
            Ok::<_, DbError>(())
        };
        Ok(self.db.run_to_end(work).await?)
    }

    /// What the app asks again and again.
    pub async fn state(&self, nonce: &str) -> Result<HandoffState, Error> {
        let row = sqlx::query_as(
            "SELECT state, pair_expires FROM public.auth_handoff \
             WHERE nonce_hash = $1 AND expires_at > now()",
        );
        let row = row.bind(nonce_hash(nonce)).fetch_optional(&self.db).await;
        let row: Option<(String, Option<OffsetDateTime>)> = row.map_err(DbError::from)?;
        let Some((state, pair_expires)) = row else {
            return Ok(HandoffState::Gone);
        };
        let state = serde_json::from_value(Value::String(state))?;
        // The browser can show a new pair.
        if state == HandoffState::AwaitingPair && is_past(pair_expires) {
            return Ok(HandoffState::AwaitingConsent);
        }
        Ok(state)
    }

    /// The code for the pair the visitor typed.
    pub async fn redeem(&self, nonce: &str, pair: &str) -> Result<Redeem, Error> {
        let (this, nonce, pair) = (self.clone(), nonce_hash(nonce), pair.to_owned());
        let work = async move { this.try_pair(&nonce, &pair).await };
        self.db.run_to_end(work).await
    }

    async fn try_pair(&self, nonce: &str, pair: &str) -> Result<Redeem, Error> {
        // ⛔ One statement counts the guess and reads the row. With a read first, many guesses at once would all find four counted. A pair
        // that has ended costs no guess.
        let row = sqlx::query_as(
            "UPDATE public.auth_handoff SET attempts = attempts + 1 \
             WHERE nonce_hash = $1 AND state = 'awaiting_pair' AND expires_at > now() \
               AND attempts < $2 AND (pair_expires IS NULL OR pair_expires > now()) \
             RETURNING code, pair_hmac",
        );
        let row = row.bind(nonce).bind(MAX_ATTEMPTS);
        let row = row.fetch_optional(self.db.one_write()).await;
        let row: Option<(Option<String>, Option<String>)> = row.map_err(DbError::from)?;
        let Some((code, stored)) = row else {
            return Ok(self.why_not(nonce).await?);
        };
        let filled = |text: Option<String>| text.filter(|text| !text.is_empty());
        let (Some(code), Some(stored)) = (filled(code), filled(stored)) else {
            return Ok(Redeem::Gone);
        };
        let expected = Secret::new(&self.pair_hmac(nonce, pair)?);
        if !expected.is_some_and(|expected| expected.is(as_hex(&stored).as_bytes())) {
            // The last guess ends the pair, not the code: the browser can show a new one.
            let after = sqlx::query_scalar(
                "UPDATE public.auth_handoff \
                 SET state = CASE WHEN attempts >= $2 THEN 'awaiting_consent' ELSE state END, \
                     pair_hmac = CASE WHEN attempts >= $2 THEN NULL ELSE pair_hmac END \
                 WHERE nonce_hash = $1 RETURNING attempts",
            );
            let after = after.bind(nonce).bind(MAX_ATTEMPTS);
            let after = after.fetch_optional(self.db.one_write()).await;
            let attempts: Option<i16> = after.map_err(DbError::from)?;
            return Ok(
                if attempts.is_some_and(|attempts| attempts >= MAX_ATTEMPTS) {
                    Redeem::Exhausted
                } else {
                    Redeem::Wrong
                },
            );
        }
        sqlx::query("UPDATE public.auth_handoff SET attempts = 0 WHERE nonce_hash = $1")
            .bind(nonce)
            .execute(self.db.one_write())
            .await
            .map_err(DbError::from)?;
        Ok(Redeem::Code(code))
    }

    /// The visitor must know why no guess was taken.
    async fn why_not(&self, nonce: &str) -> Result<Redeem, DbError> {
        let row = sqlx::query_as(
            "SELECT attempts, state, pair_expires FROM public.auth_handoff \
             WHERE nonce_hash = $1 AND expires_at > now()",
        );
        let row: Option<(i16, String, Option<OffsetDateTime>)> =
            row.bind(nonce).fetch_optional(&self.db).await?;
        Ok(match row {
            None => Redeem::Gone,
            Some((_, state, _)) if state == "void" => Redeem::Gone,
            Some((attempts, ..)) if attempts >= MAX_ATTEMPTS => Redeem::Exhausted,
            Some((_, state, end)) if state == "awaiting_pair" && is_past(end) => Redeem::Expired,
            Some(_) => Redeem::Gone,
        })
    }
}

/// What `Buffer.from(text, 'hex')` reads of a text: whole pairs of digits, up to the first that is none.
fn as_hex(text: &str) -> String {
    let digits = text
        .bytes()
        .take_while(u8::is_ascii_hexdigit)
        .map(|digit| char::from(digit.to_ascii_lowercase()));
    let mut digits: String = digits.collect();
    digits.truncate(digits.len() / 2 * 2);
    digits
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
