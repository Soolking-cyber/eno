//! `src/lib/auth/carry.ts`; unit `area:auth#2`, note `area-auth-2.md`.
//!
//! The first answers of a teacher's form, on their way from an app's built-in browser, where Google refuses to sign in, to the phone's own.
//! They wait under a token that the address carries, for 30 minutes.
//!
//! ⛔ Only the answers of step 1, by construction: [`canonical_carry`] writes them anew, so nobody can park a name, a phone number or a text
//! here. ⛔ The key is a hash of the token: a read of the database yields no working link.

#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_db::{Db, DbError, sqlx};
use eno_teachers::draft::{decode_handoff, encode_handoff};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const CARRY_TTL: Duration = Duration::from_secs(1800);

fn is_base64_url(s: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    s.bytes().all(known)
}

/// 32 random bytes in base64url, like the token of a hand-off.
#[must_use]
pub fn is_carry_token(s: &str) -> bool {
    (40..=90).contains(&s.len()) && is_base64_url(s)
}

/// The `#d=` part of the form's address. Its shape only: whoever takes it reads it.
#[must_use]
pub fn is_carry_value(s: &str) -> bool {
    (1..=4096).contains(&s.len()) && is_base64_url(s)
}

/// The value as the form would write it from its step-1 answers alone. None for what cannot be read.
#[must_use]
pub fn canonical_carry(value: &str) -> Option<String> {
    let answers = is_carry_value(value).then(|| decode_handoff(value))??;
    Some(encode_handoff(&answers)).filter(|value| is_carry_value(value))
}

fn key_of(token: &str) -> String {
    use std::fmt::Write as _;
    let mut key = String::from("carry:");
    for byte in Sha256::digest(format!("carry:{token}")) {
        // A String takes everything.
        let _ = write!(key, "{byte:02x}");
    }
    key
}

/// `false`: the token has been used for a carry.
///
/// # Errors
/// When the database gives no answer. The value may then be saved.
pub async fn put_carry(db: &Db, token: &str, value: &str) -> Result<bool, DbError> {
    let key = key_of(token);
    db.kv().set_if_absent(&key, &value, Some(CARRY_TTL)).await
}

/// As often as one asks: an answer that got lost or a page that is loaded again must not lose the form. None when there is none, when it has
/// ended and when it was dropped.
///
/// # Errors
/// When the database gives no answer.
pub async fn read_carry(db: &Db, token: &str) -> Result<Option<String>, DbError> {
    let kept = db.kv().get::<Value>(&key_of(token)).await?;
    Ok(match kept {
        Some(Value::String(value)) if is_carry_value(&value) => Some(value),
        _ => None,
    })
}

/// The answers are in the form. `false` takes their place until the token ends, so that nothing is written under it again.
///
/// ⛔ Only a carry that is there: anybody may call this, and it must not fill the table.
///
/// # Errors
/// When the database gives no answer.
pub async fn drop_carry(db: &Db, token: &str) -> Result<(), DbError> {
    // The service's login has no right on the table: `tests/sql/kv_replace_function.sql`.
    sqlx::query("SELECT public.kv_replace($1, 'false'::jsonb)")
        .bind(key_of(token))
        .execute(db.one_write())
        .await?;
    Ok(())
}

#[cfg(test)]
#[path = "carry_tests.rs"]
mod tests;
