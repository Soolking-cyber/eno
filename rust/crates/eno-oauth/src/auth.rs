//! `src/lib/api/auth.ts`: who calls the partner API (`/api/v1`) and the MCP server. The only guard there: the edge lets these paths through.
//!
//! A caller shows an API key, of which only the hash is stored, or an access token of [`crate::oauth`].
#![warn(unused, clippy::all)]

use std::{fmt, time::Duration};

use axum::http::{HeaderMap, StatusCode, header};
use eno_base::listing_removed::LISTING_REMOVED;
use eno_db::{Db, DbError, DbTime, RateLimit, Window};
use eno_guard::ClientIp;
use indexmap::IndexSet;
use js_compat::text::{is_space, trim, trim_start};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    oauth::{looks_like_access_token, random, words},
    oauth_grant::{GRANT_MAX_AGE_SECONDS, Grants},
};

/// Of one key, and of all access tokens made from it, together.
pub const API_RATE_PER_MIN: i32 = 600;
/// The length of all three windows, in seconds.
pub const API_RATE_WINDOW_SEC: i32 = 60;
/// Of one address without a good credential. Vietnamese mobile networks put thousands of people behind one address, so it is not tight.
pub const ANON_RATE_PER_MIN: i32 = 240;

const KEY_ALPHABET: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const KEY_BODY_LENGTH: usize = 32;

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `ApiKey.hashedKey` of an API key.
#[must_use]
pub fn hash_api_key(raw: &str) -> String {
    hex(&Sha256::digest(raw))
}

/// `API_KEY_RE`: `eno_live_` or `eno_test_`, then at least 32 letters and digits.
#[must_use]
pub fn is_api_key(raw: &str) -> bool {
    let body = raw
        .strip_prefix("eno_live_")
        .or_else(|| raw.strip_prefix("eno_test_"));
    body.is_some_and(|body| {
        body.len() >= KEY_BODY_LENGTH && body.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEnv {
    Live,
    Test,
}

/// A new API key.
#[derive(Clone, PartialEq, Eq)]
pub struct NewKey {
    /// Shown to the shop once and never stored.
    pub secret: String,
    /// What the dashboard shows later.
    pub prefix: String,
    pub hashed_key: String,
}

/// Its secret must not reach a log.
impl fmt::Debug for NewKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewKey").finish_non_exhaustive()
    }
}

/// The source of random bytes gave none that could be used, 64 times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyError;

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("api_key_generator_entropy_exhausted")
    }
}

impl std::error::Error for KeyError {}

/// Every letter is equally likely: a byte from 248 (4 x 62) on is thrown away, not folded back.
pub fn generate_api_key(
    env: KeyEnv,
    mut random: impl FnMut(&mut [u8; 32]),
) -> Result<NewKey, KeyError> {
    let mut secret = String::from(match env {
        KeyEnv::Live => "eno_live_",
        KeyEnv::Test => "eno_test_",
    });
    let whole = secret.len() + KEY_BODY_LENGTH;
    for _ in 0..64 {
        let mut bytes = [0; 32];
        random(&mut bytes);
        let usable = bytes.iter().filter(|byte| **byte < 248);
        let letters = usable.map(|byte| char::from(KEY_ALPHABET[usize::from(byte % 62)]));
        secret.extend(letters.take(whole - secret.len()));
        if secret.len() == whole {
            return Ok(NewKey {
                prefix: secret[..16].to_owned(),
                hashed_key: hash_api_key(&secret),
                secret,
            });
        }
    }
    Err(KeyError)
}

/// [`generate_api_key`] for a shop, with random bytes from the system.
pub fn new_api_key() -> Result<NewKey, KeyError> {
    generate_api_key(KeyEnv::Live, |bytes| *bytes = random())
}

/// Who calls, and what they may do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiAuth {
    /// The row of `ApiKey`, also of an access token.
    pub key_id: String,
    /// Empty for a sign-in of a person without a shop. No shop has that id.
    pub seller_id: String,
    pub profile_id: Uuid,
    pub scopes: IndexSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChallengeError {
    InvalidToken,
    InsufficientScope,
}

impl ChallengeError {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidToken => "invalid_token",
            Self::InsufficientScope => "insufficient_scope",
        }
    }
}

/// What `WWW-Authenticate` says (RFC 6750, 3.1). No error where no credential came at all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthChallenge {
    pub error: Option<ChallengeError>,
    /// The scope the call needed.
    pub scope: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiRefusal {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    /// `None` where nothing was counted: then there is no budget to tell of.
    pub rate: Option<RateLimit>,
    pub challenge: Option<AuthChallenge>,
}

impl ApiRefusal {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            rate: None,
            challenge: None,
        }
    }

    fn unauthorized(message: &str) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "unauthorized", message)
    }

    /// A credential came, and it is bad, expired or revoked.
    fn invalid_token(message: &str) -> Self {
        Self {
            challenge: Some(AuthChallenge {
                error: Some(ChallengeError::InvalidToken),
                scope: None,
            }),
            ..Self::unauthorized(message)
        }
    }

    fn missing_scope(what: &str, scope: &str) -> Self {
        let message = format!("This {what} is missing the \"{scope}\" scope.");
        Self {
            challenge: Some(AuthChallenge {
                error: Some(ChallengeError::InsufficientScope),
                scope: Some(scope.to_owned()),
            }),
            ..Self::new(StatusCode::FORBIDDEN, "insufficient_scope", message)
        }
    }

    fn rate_limited(message: &str, rate: RateLimit) -> Self {
        Self {
            rate: Some(rate),
            ..Self::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited", message)
        }
    }

    fn unavailable(error: &DbError) -> Self {
        tracing::error!(%error, "a caller of the partner API could not be checked");
        let message = "Authentication is temporarily unavailable.";
        Self::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable", message)
    }
}

/// `Authorization: Bearer …`, empty without one. Read as Latin-1, as Node reads a header.
fn bearer(headers: &HeaderMap) -> String {
    let value = headers.get(header::AUTHORIZATION);
    let value = value.map_or(&[][..], |value| value.as_bytes());
    let value: String = value.iter().copied().map(char::from).collect();
    let credential = trim(&value).split_at_checked(6).and_then(|(kind, rest)| {
        (kind.eq_ignore_ascii_case("bearer") && rest.starts_with(is_space)).then_some(rest)
    });
    trim_start(credential.unwrap_or_default()).to_owned()
}

/// Whether an API key came, good or not. Not so an access token, a word we do not know, or nothing.
#[must_use]
pub fn carries_api_key(headers: &HeaderMap) -> bool {
    is_api_key(&bearer(headers))
}

/// Who calls with this credential, if they may do what needs `scope`. `resource` is the MCP server's address where that server asks: the
/// token of a sign-in is good there and nowhere else.
///
/// The [`RateLimit`] is for the headers of the answer.
pub async fn resolve_api_key(
    grants: &Grants,
    headers: &HeaderMap,
    ip: &ClientIp,
    scope: Option<&str>,
    resource: Option<&str>,
) -> Result<(ApiAuth, RateLimit), ApiRefusal> {
    let raw = bearer(headers);
    if looks_like_access_token(&raw) {
        return by_token(grants, &raw, scope, resource).await;
    }
    let db = &grants.db;
    if !is_api_key(&raw) {
        let message = "Missing or malformed API key. Send `Authorization: Bearer eno_live_…`.";
        return Err(if raw.is_empty() {
            refuse_stranger(db, ip, ApiRefusal::unauthorized(message)).await
        } else {
            refuse_stranger(db, ip, ApiRefusal::invalid_token(message)).await
        });
    }
    type Row = (String, String, Uuid, String);
    // `scripts/rust-login-partner-keys.sql`: only a key that stands and has a shop, as every key has.
    let row: Result<Option<Row>, _> =
        sqlx::query_as(r#"SELECT id, "sellerId", "profileId", scopes FROM api_key_caller($1)"#)
            .bind(hash_api_key(&raw))
            .fetch_optional(db)
            .await;
    let row = row.map_err(|error| ApiRefusal::unavailable(&error.into()))?;
    let Some((key_id, seller_id, profile_id, scopes)) = row else {
        // Counted with the malformed ones: whoever tries out keys sends well-formed ones.
        let refusal = ApiRefusal::invalid_token("Invalid or revoked API key.");
        return Err(refuse_stranger(db, ip, refusal).await);
    };
    let auth = ApiAuth {
        key_id,
        seller_id,
        profile_id,
        scopes: words(&scopes).map(str::to_owned).collect(),
    };
    auth.need("key", scope)?;
    let window = Window::seconds(API_RATE_WINDOW_SEC);
    // ⛔ Strict: the limit holds also when the database does not answer.
    let rate = db
        .rate_limit_strict("apiv1", &auth.key_id, API_RATE_PER_MIN, window)
        .await;
    let rate = within(rate)?;
    note_use(db, &auth.key_id);
    Ok((auth, rate))
}

async fn by_token(
    grants: &Grants,
    raw: &str,
    scope: Option<&str>,
    resource: Option<&str>,
) -> Result<(ApiAuth, RateLimit), ApiRefusal> {
    let now = DbTime::now().millis().div_euclid(1000);
    let token = grants.oauth.verify_access_token(raw, now);
    let token = token.and_then(|token| Some((Uuid::parse_str(&token.profile_id).ok()?, token)));
    let Some((profile_id, token)) = token else {
        return Err(ApiRefusal::invalid_token(
            "Invalid or expired access token.",
        ));
    };
    if let Some(aud) = token.aud.filter(|aud| !aud.is_empty()) {
        if resource != Some(&*aud) {
            return Err(ApiRefusal::invalid_token(
                "This access token was issued for another resource.",
            ));
        }
        // On every call, so that a disconnect or a suspension does not wait for the token to run out.
        let living = grant_lives(grants, &token.key_id).await;
        if !living.map_err(|error| ApiRefusal::unavailable(&error))? {
            return Err(ApiRefusal::invalid_token(
                "This connection has ended. Sign in again.",
            ));
        }
    } else {
        let living = key_lives(&grants.db, &token.key_id).await;
        if !living.map_err(|error| ApiRefusal::unavailable(&error))? {
            return Err(ApiRefusal::invalid_token(
                "Invalid or expired access token.",
            ));
        }
    }
    let auth = ApiAuth {
        key_id: token.key_id,
        seller_id: token.seller_id,
        profile_id,
        scopes: token.scopes,
    };
    auth.need("token", scope)?;
    let window = Window::seconds(API_RATE_WINDOW_SEC);
    let db = &grants.db;
    let rate = db
        .rate_limit("apiv1", &auth.key_id, API_RATE_PER_MIN, window)
        .await;
    Ok((auth, within(rate)?))
}

impl ApiAuth {
    fn need(&self, what: &str, scope: Option<&str>) -> Result<(), ApiRefusal> {
        match scope.filter(|scope| !scope.is_empty()) {
            Some(scope) if !self.scopes.contains(scope) => {
                Err(ApiRefusal::missing_scope(what, scope))
            }
            _ => Ok(()),
        }
    }
}

fn within(rate: RateLimit) -> Result<RateLimit, ApiRefusal> {
    if rate.success {
        return Ok(rate);
    }
    let message = "Rate limit exceeded. Slow down or back off.";
    Err(ApiRefusal::rate_limited(message, rate))
}

/// Counts one more failure of this address, and answers with `refusal` until there are too many.
async fn refuse_stranger(db: &Db, ip: &ClientIp, refusal: ApiRefusal) -> ApiRefusal {
    let window = Window::seconds(API_RATE_WINDOW_SEC);
    let rate = db
        .rate_limit("apiv1-anon", &ip.0, ANON_RATE_PER_MIN, window)
        .await;
    if rate.success {
        ApiRefusal {
            rate: Some(rate),
            ..refusal
        }
    } else {
        ApiRefusal::rate_limited("Too many unauthenticated requests. Slow down.", rate)
    }
}

/// Whether the API key that bought a token still opens its shop: the same question [`by_key`] asks.
async fn key_lives(db: &Db, id: &str) -> Result<bool, DbError> {
    let lives = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "ApiKey" WHERE id = $1 AND "revokedAt" IS NULL AND "sellerId" <> '')"#,
    );
    Ok(lives.bind(id).fetch_one(db).await?)
}

/// Whether the grant behind the token of a sign-in still stands. One whose person may no longer connect is ended here, not only refused:
/// giving the account back must not bring it to life again.
async fn grant_lives(grants: &Grants, id: &str) -> Result<bool, DbError> {
    type Row = (Option<DbTime>, DbTime, Uuid, Option<String>);
    let row: Option<Row> = sqlx::query_as(
        r#"SELECT "revokedAt", "createdAt", "profileId", "sellerId" FROM "ApiKey" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(&grants.db)
    .await?;
    let Some((None, created_at, profile_id, seller_id)) = row else {
        return Ok(false);
    };
    if created_at.millis() + GRANT_MAX_AGE_SECONDS * 1000 <= DbTime::now().millis() {
        return Ok(false);
    }
    let eligible = grants
        .grant_eligible(profile_id, seller_id.as_deref())
        .await?;
    if !eligible {
        let (db, id) = (grants.db.clone(), id.to_owned());
        let end = async move { end_grant(&db, &id, DbTime::now()).await };
        grants.db.run_to_end(end).await?;
    }
    Ok(eligible)
}

/// Ends a grant that has not ended yet.
pub(crate) async fn end_grant(db: &Db, id: &str, now: DbTime) -> Result<(), DbError> {
    sqlx::query(r#"UPDATE "ApiKey" SET "revokedAt" = $2 WHERE id = $1 AND "revokedAt" IS NULL"#)
        .bind(id)
        .bind(now)
        .execute(db.one_write())
        .await?;
    Ok(())
}

/// [`touch`] of an API key, for a login without a right on the table.
fn note_use(db: &Db, id: &str) {
    let (work, id) = (db.clone(), id.to_owned());
    let op = "apiKey.touchLastUsed";
    db.spawn_tracked(op, Duration::from_secs(15), async move {
        let done = sqlx::query("SELECT api_key_used($1)")
            .bind(id)
            .execute(work.one_write())
            .await;
        if let Err(error) = done {
            tracing::error!(%error, op, "the last use of a key was not noted");
        }
    });
}

/// Notes the last use of a key. The caller does not wait for it, and its failure is only logged, as `op`.
pub(crate) fn touch(db: &Db, id: &str, used: DbTime, op: &'static str) {
    let (work, id) = (db.clone(), id.to_owned());
    db.spawn_tracked(op, Duration::from_secs(15), async move {
        let done = sqlx::query(r#"UPDATE "ApiKey" SET "lastUsedAt" = $2 WHERE id = $1"#)
            .bind(id)
            .bind(used)
            .execute(work.one_write())
            .await;
        if let Err(error) = done {
            tracing::error!(%error, op, "the last use of a key was not noted");
        }
    });
}

/// Whether this listing is of this shop. Whatever is not, a removed one and one we could not read too, is "not found" to the caller.
pub async fn listing_owned_by(db: &Db, listing: &str, seller: &str) -> bool {
    let row: Result<Option<(String, String)>, _> =
        sqlx::query_as(r#"SELECT "sellerId", status FROM "Listing" WHERE id = $1"#)
            .bind(listing)
            .fetch_optional(db)
            .await;
    matches!(row, Ok(Some((owner, status))) if owner == seller && status != LISTING_REMOVED)
}

#[cfg(test)]
#[path = "auth_tests.rs"]
mod tests;
