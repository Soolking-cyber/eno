//! `src/lib/identity/challenge.ts`; unit `area:seller#1`, note `area-seller-1.md`.
//!
//! One attempt at the identity check. A challenge is given only to someone who has affirmed the declaration, and it is three things: the
//! receipt of that consent, the key to the upload of a document, and a token that one submission burns.
//!
//! ⛔ The code itself is told once and never stored, only its hash: whoever reads the store could spend it otherwise.
//!
//! Next and Rust read each other's records, so the keys and the names of the fields are fixed. The store is emptied when the database
//! crashes; everybody then starts again.
#![warn(unused, clippy::all, clippy::todo)]

use std::{fmt, time::Duration};

use eno_db::{Db, DbError, DbTime, sqlx};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::compliance_declaration::{Affirmed, sha256_hex};

/// Without the letters and digits that look alike in handwriting.
const ALPHABET: &[u8; 20] = b"34679ACDEFHKMNPRTWXY";
const CODE_LENGTH: usize = 6;
pub const CHALLENGE_TTL: Duration = Duration::from_secs(600);
/// Between two codes for one person, so that nobody collects them.
pub const ISSUE_COOLDOWN: Duration = Duration::from_secs(60);

#[derive(Clone, PartialEq)]
pub enum Issued {
    Ok { code: String, expires_at: DbTime },
    Cooldown { retry_after_sec: i64 },
}

/// It holds a secret, which may not reach a log.
impl fmt::Debug for Issued {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Issued").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChallengeRefusal {
    NoChallenge,
    Expired,
    Mismatch,
}

#[derive(Clone)]
pub struct Spent {
    /// In capitals, without what was typed between the letters. It is spent, so the case keeps it as evidence.
    pub code: String,
    /// The affirmation that opened this attempt. `None`: the record has none, and none may be made up.
    pub declaration: Option<Affirmed>,
}

/// It names a person's address.
impl fmt::Debug for Spent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Spent").finish_non_exhaustive()
    }
}

/// The record in the store. Times are milliseconds.
#[derive(Serialize, Deserialize)]
struct Stored {
    h: String,
    exp: i64,
    #[serde(rename = "issuedAt", default)]
    issued_at: i64,
    #[serde(default)]
    decl: Option<StoredDeclaration>,
}

#[derive(Serialize, Deserialize)]
struct StoredDeclaration {
    v: String,
    h: String,
    at: i64,
    #[serde(default)]
    ip: Option<String>,
}

impl StoredDeclaration {
    fn affirmed(self) -> Option<Affirmed> {
        Some(Affirmed {
            version: self.v,
            hash: self.h,
            declared_at: DbTime::from_millis(self.at)?,
            ip: self.ip,
        })
    }
}

fn key(profile: Uuid) -> String {
    format!("idv:challenge:{profile}")
}

fn cooldown_key(profile: Uuid) -> String {
    format!("idv:challenge:cool:{profile}")
}

/// With the person in it, so that one code has another hash for everybody.
fn hash_code(profile: Uuid, code: &str) -> String {
    sha256_hex(&format!("idv:v1:{profile}:{code}"))
}

/// Every letter is as likely as the others: the bytes above the last whole round of the alphabet are thrown away.
fn generate_code() -> Result<String, DbError> {
    let mut code = String::with_capacity(CODE_LENGTH);
    while code.len() < CODE_LENGTH {
        let mut random = [0; 16];
        getrandom::fill(&mut random)
            .map_err(|error| sqlx::Error::Protocol(format!("no random bytes: {error}")))?;
        let drawn = random.iter().map(|byte| usize::from(*byte));
        let fair = drawn.filter(|byte| *byte < 256 - 256 % ALPHABET.len());
        let letters = fair.filter_map(|byte| ALPHABET.get(byte % ALPHABET.len()));
        let missing = CODE_LENGTH - code.len();
        code.extend(letters.take(missing).map(|letter| char::from(*letter)));
    }
    Ok(code)
}

fn later(at: DbTime, by: Duration) -> DbTime {
    let by = i64::try_from(by.as_millis()).unwrap_or(0);
    DbTime::from_millis(at.millis().saturating_add(by)).unwrap_or(at)
}

/// A new code, in the place of the one before. ⛔ It opens the upload of documents, so it needs the declaration.
///
/// # Errors
/// The database's. A code may be stored then that nobody was told; the next one takes its place.
pub async fn issue_challenge(
    db: &Db,
    profile: Uuid,
    d: &Affirmed,
    now: DbTime,
) -> Result<Issued, DbError> {
    let kv = db.kv();
    let until: Option<i64> = kv.get(&cooldown_key(profile)).await?;
    if let Some(until) = until.filter(|until| *until != 0) {
        let left = until.saturating_sub(now.millis()).max(1);
        // Rounded up.
        let retry_after_sec = (left - 1) / 1000 + 1;
        return Ok(Issued::Cooldown { retry_after_sec });
    }
    let code = generate_code()?;
    let expires_at = later(now, CHALLENGE_TTL);
    let record = Stored {
        h: hash_code(profile, &code),
        exp: expires_at.millis(),
        issued_at: now.millis(),
        decl: Some(StoredDeclaration {
            v: d.version.clone(),
            h: d.hash.clone(),
            at: d.declared_at.millis(),
            ip: d.ip.clone(),
        }),
    };
    kv.set(&key(profile), &record, Some(CHALLENGE_TTL)).await?;
    let until = later(now, ISSUE_COOLDOWN).millis();
    kv.set(&cooldown_key(profile), &until, Some(ISSUE_COOLDOWN))
        .await?;
    Ok(Issued::Ok { code, expires_at })
}

/// Checks a code and burns the challenge, ⛔ also when the code is wrong: otherwise it could be guessed for as long as it lives.
///
/// Two submissions at once can both read the record before it is gone. What bounds the guesses is the limit of the route, five a day.
///
/// # Errors
/// The database's. The challenge may be burnt then.
pub async fn consume_challenge(
    db: &Db,
    profile: Uuid,
    submitted: &str,
    now: DbTime,
) -> Result<Result<Spent, ChallengeRefusal>, DbError> {
    let key = key(profile);
    let kv = db.kv();
    let Some(record) = kv.get::<Stored>(&key).await? else {
        return Ok(Err(ChallengeRefusal::NoChallenge));
    };
    kv.delete(&key).await?;
    if record.exp <= now.millis() {
        return Ok(Err(ChallengeRefusal::Expired));
    }
    let typed = submitted.chars().filter(char::is_ascii_alphanumeric);
    let code: String = typed.map(|letter| letter.to_ascii_uppercase()).collect();
    if code.len() != CODE_LENGTH || hash_code(profile, &code) != record.h {
        return Ok(Err(ChallengeRefusal::Mismatch));
    }
    let declaration = record.decl.and_then(StoredDeclaration::affirmed);
    Ok(Ok(Spent { code, declaration }))
}

/// Whether this person has affirmed the declaration and may upload now. It burns nothing: two photos are sent before the submission.
///
/// ⛔ A record without the declaration is a no here. Whether somebody agreed is then not known, and that is no reason to collect.
///
/// # Errors
/// The database's.
pub async fn has_live_challenge(db: &Db, profile: Uuid, now: DbTime) -> Result<bool, DbError> {
    let record: Option<Stored> = db.kv().get(&key(profile)).await?;
    Ok(record.is_some_and(|record| record.exp > now.millis() && record.decl.is_some()))
}

#[cfg(test)]
#[path = "identity_challenge_tests.rs"]
mod tests;
