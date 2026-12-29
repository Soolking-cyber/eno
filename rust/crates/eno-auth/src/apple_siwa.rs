//! `src/lib/auth/apple-siwa.ts`; unit `shared:lib/auth#1`, note `shared-lib_auth-1.md`. The server half of Sign in with Apple.
//!
//! GoTrue owns the session. What it does not keep is Apple's refresh token, and Apple demands that deleting an account revokes it. So a
//! sign-in keeps the token here, sealed; the erasure of the account queues it in its own transaction and revokes it; what Apple could not
//! take then, the daily retry (`/api/cron/apple-revocations`) tries for 14 days.
//!
//! A row of `apple_siwa_token` is *active* (`queued_at` is null: an account holds it) or *queued* (the retry owns it). No active row may
//! outlive its account: it would keep a live credential for good. One lock per Apple ID, taken by every store and every settle, in both
//! apps, makes "does a living account hold this Apple ID?" and the revoke that depends on the answer one step.
//!
//! A missing setting is an answer ([`AppleCallError::Unconfigured`]), never a failure. No token, code or secret reaches a log.
//!
//! GoTrue's own tables are read through the functions of `tests/sql/apple_siwa_functions.sql`: the login has no right on schema `auth`.
#![warn(unused, clippy::all)]

use std::{
    fmt,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use aws_lc_rs::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce as Iv, UnboundKey},
    digest,
    rand::SystemRandom,
    signature::{
        EcdsaCurve, EcdsaKeyPair, EcdsaSignatureFormat, EcdsaSigningAlgorithm, Ed25519KeyPair,
        RsaKeyPair,
    },
};
use eno_base::apple_signin::AppleFlag;
use eno_core::cx::Config;
use eno_db::{Db, DbError, DbErrorKind, LockKey, Tx, TxOptions};
use eno_fetch::{Bounds, Call, Fetch, Redirects};
use js_compat::{
    base64::{decode_lenient, encode_url},
    json,
    text::{to_lower_case, trim, utf16_len},
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::{Executor, Postgres};
use time::OffsetDateTime;
use uuid::Uuid;

pub const APPLE_ISSUER: &str = "https://appleid.apple.com";
pub const APPLE_NONCE_COOKIE: &str = "eno_apple_nonce";
pub const APPLE_NONCE_PATH: &str = "/api/auth/apple";
pub const APPLE_NONCE_TTL_S: i64 = 600;
/// A queued token is tried once a day for at most this long after the erasure, then dropped, and somebody is told.
pub const APPLE_REVOKE_GIVE_UP_MS: i64 = 14 * 24 * 60 * 60 * 1000;
/// With less than this left of a deadline no further call to Apple is started.
pub const APPLE_MIN_CALL_MS: i64 = 1_000;

/// Every call to Apple and to GoTrue: a slow one can delay a sign-in or a deletion, never hang it.
const CALL_LIMIT: Duration = Duration::from_secs(5);
const MIN_CALL: Duration = Duration::from_millis(APPLE_MIN_CALL_MS.unsigned_abs());
const CLIENT_SECRET_TTL_S: i64 = 300;
const ANSWER: usize = 64 * 1024;
const USER_ANSWER: usize = 1024 * 1024;

/// A store is on the sign-in path: it waits briefly for the lock, and the person signs in without a kept token if a settle holds it.
const STORE_LOCK_WAIT: Duration = Duration::from_secs(2);
/// Longer than any one settle holds the lock.
const SETTLE_LOCK_WAIT: Duration = Duration::from_secs(25);
/// The same for a settle on the request path of an erasure.
const ERASURE_LOCK_WAIT: Duration = Duration::from_secs(3);
const SETTLE_WAIT: Duration = Duration::from_secs(10);
const SETTLE_LIMIT: Duration = Duration::from_secs(90);
/// For the last writes, after Apple's last answer.
const SETTLE_SLACK: Duration = Duration::from_secs(5);
/// Up to three calls to Apple follow each other without a statement in between.
const SETTLE_IDLE: Duration = Duration::from_secs(30);

/// In a test the line is kept instead of printed.
#[cfg(not(test))]
use eno_base::log::{ErrorInfo, log_error, log_warn};
#[cfg(test)]
use tests::{ErrorInfo, log_error, log_warn};

fn warn(event: &str, context: Value) {
    let context = match context {
        Value::Object(context) => context,
        _ => Map::new(),
    };
    log_warn(event, context);
}

/// What a log may say of a failed statement.
fn code_of(error: &DbError) -> String {
    error.sqlstate().unwrap_or_else(|| "error".to_owned())
}

/// The table is made by hand (`scripts/apple-siwa-ddl.mjs`), so a database can lack it.
fn is_missing_table(error: &DbError) -> bool {
    error.sqlstate().as_deref() == Some("42P01")
}

fn millis(time: Duration) -> String {
    format!("{}ms", time.as_millis())
}

// ── Settings ──

enum SigningKey {
    Ec(EcdsaKeyPair),
    /// A private key that cannot sign what Apple asks for.
    Unfit,
}

/// Read once at the start; the key when the first client secret is asked for.
pub struct AppleConfig {
    team_id: Option<String>,
    key_id: Option<String>,
    private_key: Option<String>,
    key: OnceLock<Option<SigningKey>>,
    services_id: Option<String>,
    bundle_id: Option<String>,
    token_key: Option<[u8; 32]>,
    ios: bool,
    flag_set: bool,
    /// The address of GoTrue and the key that opens its admin half.
    gotrue: Option<(String, String)>,
    /// [`APPLE_ISSUER`]; a test has its own.
    apple: String,
}

/// It holds secrets, which must not reach a log.
impl fmt::Debug for AppleConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppleConfig").finish_non_exhaustive()
    }
}

impl AppleConfig {
    /// `flag` is `NEXT_PUBLIC_APPLE_SIGNIN`, which must be the one the Next build had.
    #[must_use]
    pub fn new(config: &Config, flag: &AppleFlag) -> Self {
        let env = |name: &str| {
            let value = config.get(name).map(trim);
            value.filter(|v| !v.is_empty()).map(str::to_owned)
        };
        Self {
            team_id: env("APPLE_SIWA_TEAM_ID"),
            key_id: env("APPLE_SIWA_KEY_ID"),
            private_key: env("APPLE_SIWA_PRIVATE_KEY"),
            key: OnceLock::new(),
            services_id: env("APPLE_SIWA_SERVICES_ID"),
            bundle_id: env("APPLE_SIWA_BUNDLE_ID"),
            token_key: env("APPLE_TOKEN_ENC_KEY").and_then(|raw| token_key(&raw)),
            ios: flag.ios,
            flag_set: flag.ios || flag.web || flag.web_test,
            gotrue: env("NEXT_PUBLIC_SUPABASE_URL").zip(env("SUPABASE_SECRET_KEY")),
            apple: APPLE_ISSUER.to_owned(),
        }
    }

    fn signing_key(&self) -> Option<&SigningKey> {
        let read = || {
            let key = signing_key(self.private_key.as_deref()?);
            if key.is_none() {
                // It counts as missing, but a typo must not look like a value nobody set.
                warn("[auth] apple_key_invalid", json!({}));
            }
            key
        };
        self.key.get_or_init(read).as_ref()
    }
}

/// Apple's `.p8`: base64 of the file, which is what the server's script writes, or the text itself, perhaps with `\n` spelled out.
fn signing_key(raw: &str) -> Option<SigningKey> {
    let pem = if raw.contains("BEGIN") {
        raw.replace("\\n", "\n")
    } else {
        String::from_utf8_lossy(&decode_lenient(raw)).into_owned()
    };
    let (label, der) = pem_block(&pem)?;
    let curves = [EcdsaCurve::P256, EcdsaCurve::P384, EcdsaCurve::P521];
    let ec = curves.into_iter().find_map(|curve| {
        let algorithm =
            EcdsaSigningAlgorithm::get(curve, &digest::SHA256, EcdsaSignatureFormat::Fixed)?;
        match label {
            "PRIVATE KEY" => EcdsaKeyPair::from_pkcs8(algorithm, &der).ok(),
            "EC PRIVATE KEY" => EcdsaKeyPair::from_private_key_der(algorithm, &der).ok(),
            _ => None,
        }
    });
    let unfit = || {
        let known = Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der).is_ok()
            || RsaKeyPair::from_pkcs8(&der).is_ok();
        (label == "PRIVATE KEY" && known).then_some(SigningKey::Unfit)
    };
    ec.map(SigningKey::Ec).or_else(unfit)
}

/// The label and the bytes of the first block, read as BoringSSL reads it in Bun: line by line, whatever stands around the block.
fn pem_block(pem: &str) -> Option<(&str, Vec<u8>)> {
    let pem = pem.strip_prefix('\u{feff}').unwrap_or(pem);
    let mut lines = pem
        .split('\n')
        .map(|line| line.trim_end_matches(|c: char| c <= ' ' || !c.is_ascii()));
    let label = loop {
        let name = lines.next()?.strip_prefix("-----BEGIN ");
        match name.and_then(|name| name.strip_suffix("-----")) {
            // `openssl ecparam` writes one in front of the key.
            None | Some("EC PARAMETERS") => {}
            Some(label) => break label,
        }
    };
    let mut text = String::new();
    let end = loop {
        let line = lines.next()?;
        match line.strip_prefix("-----END ") {
            Some(end) => break end,
            None => text.push_str(line.trim_start()),
        }
    };
    let letters = text.trim_end_matches('=');
    let whole = text.len().is_multiple_of(4)
        && text.len() - letters.len() <= 2
        && letters
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'));
    (end.strip_suffix("-----") == Some(label) && whole).then(|| (label, decode_lenient(&text)))
}

/// 32 bytes, as 64 hex digits or as base64.
fn token_key(raw: &str) -> Option<[u8; 32]> {
    let hex = raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit());
    let bytes = if hex {
        let digit = |b: u8| (b as char).to_digit(16).and_then(|d| u8::try_from(d).ok());
        let (pairs, _) = raw.as_bytes().as_chunks::<2>();
        pairs
            .iter()
            .map(|[high, low]| Some(digit(*high)? << 4 | digit(*low)?))
            .collect::<Option<Vec<u8>>>()?
    } else {
        decode_lenient(raw)
    };
    bytes.try_into().ok()
}

// ── The nonce of the native flow: `/api/auth/apple/nonce` mints it, `/api/auth/apple/native` spends it ──

/// The app sees only the hash, which comes back in Apple's token; the raw value stays in our cookie.
#[derive(Clone)]
pub struct Nonce {
    pub raw: String,
    pub hashed: String,
}

/// It holds a secret, which must not reach a log.
impl fmt::Debug for Nonce {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Nonce").finish_non_exhaustive()
    }
}

pub fn new_apple_nonce() -> Result<Nonce, getrandom::Error> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)?;
    let raw = encode_url(&bytes);
    let hashed = hash_apple_nonce(&raw);
    Ok(Nonce { raw, hashed })
}

/// SHA-256 of the text, in hex.
#[must_use]
pub fn hash_apple_nonce(raw: &str) -> String {
    let hash = digest::digest(&digest::SHA256, raw.as_bytes());
    hash.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// The payload of a JWT, **unverified**: for checks that come before the real one, and for a token Apple itself just handed us.
#[must_use]
pub fn decode_jwt_payload(token: &str) -> Option<Map<String, Value>> {
    let part = token.split('.').nth(1).filter(|part| !part.is_empty())?;
    match json::parse(&String::from_utf8_lossy(&decode_lenient(part))) {
        Ok(Value::Object(payload)) => Some(payload),
        _ => None,
    }
}

// ── Answers ──

/// Why a call to Apple did not succeed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppleCallError {
    /// The code or token is bad, used, expired or already revoked.
    InvalidGrant,
    /// Our secret is refused: a fault of the configuration, never the person's.
    InvalidClient,
    Unconfigured,
    /// No answer.
    Network,
    /// 5xx or 429.
    Server,
    /// Any other refusal.
    Rejected,
}

impl AppleCallError {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidGrant => "invalid_grant",
            Self::InvalidClient => "invalid_client",
            Self::Unconfigured => "unconfigured",
            Self::Network => "network",
            Self::Server => "server",
            Self::Rejected => "rejected",
        }
    }
}

/// Whether Apple accepts the configuration of one client right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeResult {
    Ok,
    InvalidClient,
    Unconfigured,
    Unreachable,
    Unexpected,
}

/// What Apple gave for a code. `sub` is read off Apple's own token: keep nothing that belongs to another Apple ID than the one signed in.
#[derive(Clone)]
pub struct Exchanged {
    pub refresh_token: Option<String>,
    pub sub: Option<String>,
}

/// Its secret must not reach a log.
impl fmt::Debug for Exchanged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Exchanged").finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct StoreToken {
    pub user_id: Uuid,
    pub client_id: String,
    pub apple_sub: String,
    pub refresh_token: String,
}

/// Its secret must not reach a log.
impl fmt::Debug for StoreToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoreToken").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    Stored,
    Unconfigured,
    Failed,
}

/// Whether an account has an Apple identity. `None` is a proof, never a default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityState {
    Apple,
    None,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserState {
    Present,
    /// Never said on a doubt: a wrong "gone" revokes a living account's authorization.
    Gone,
    Unknown,
}

/// The queued rows of one account for one Apple ID. They share one authorization at Apple, so they are settled together.
#[derive(Clone, Debug)]
pub struct SettleTarget {
    pub user_id: Uuid,
    pub apple_sub: String,
    pub client_ids: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SettleOpts {
    /// Ask first whether a living account holds the Apple ID. The retry does. The erasure does not: until GoTrue deletes the login, that
    /// account holds it itself.
    pub live_check: bool,
    /// Clients whose secret Apple refuses today: their rows are not sent.
    pub refused_clients: Vec<String>,
    /// A row that waited this long since the erasure and still fails is dropped.
    pub give_up_after_ms: Option<i64>,
    /// For the request path of an erasure. What cannot be settled in time stays queued.
    pub deadline: Option<Instant>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettleOutcome {
    pub client_id: String,
    pub outcome: Settled,
}

/// What became of a queued row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settled {
    /// Validated and revoked; the row is gone.
    Revoked,
    /// Already dead at Apple; the row is gone. Only the person can check that eno left their Apple Account.
    Manual,
    /// A living account holds this Apple ID, so nothing was revoked; the row is gone.
    Dropped,
    /// Apple was not asked; again a day later, and no attempt is counted.
    Deferred,
    /// Not queued any more when the lock was granted.
    Skipped,
    /// Apple could not take it now; again a day later.
    Retried { error: &'static str },
    /// Still failing after the give-up time; the row is gone and the caller tells somebody.
    GaveUp { error: &'static str, attempts: i32 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Orphans {
    /// Accounts looked up, also those the deadline left out.
    pub candidates: usize,
    /// Rows.
    pub queued: u64,
    /// Accounts.
    pub unconfirmed: usize,
}

/// A token Apple found good, or what to do with its row.
enum Check {
    Valid(String),
    Dead,
    Retry(&'static str),
}

const DEADLINE: &str = "deadline";

/// No client secret.
#[derive(Debug, PartialEq, Eq)]
enum NoSecret {
    Unconfigured,
    /// The key cannot sign. TypeScript throws.
    Unfit,
}

impl From<NoSecret> for AppleCallError {
    /// A settle in TypeScript catches the throw and calls it `network`.
    fn from(why: NoSecret) -> Self {
        match why {
            NoSecret::Unconfigured => Self::Unconfigured,
            NoSecret::Unfit => Self::Network,
        }
    }
}

/// The private key is of a kind that cannot sign what Apple asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnfitKey;

impl fmt::Display for UnfitKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("APPLE_SIWA_PRIVATE_KEY cannot sign ES256")
    }
}

impl std::error::Error for UnfitKey {}

enum GoTrueUser {
    Found(Value),
    Gone,
    Unknown,
}

// ── Apple, GoTrue and the kept tokens ──

/// One for the service; a clone is the same one.
#[derive(Clone, Debug)]
pub struct Apple {
    cfg: Arc<AppleConfig>,
    http: Fetch,
}

impl Apple {
    /// `http` must reach Apple and `NEXT_PUBLIC_SUPABASE_URL`, and must never ask twice ([`eno_fetch::HangUp::Fails`]): a code is spent by
    /// the first question.
    #[must_use]
    pub fn new(cfg: AppleConfig, http: Fetch) -> Self {
        Self {
            cfg: Arc::new(cfg),
            http,
        }
    }

    /// The app: the audience of the native flow, and the client its tokens belong to.
    #[must_use]
    pub fn bundle_id(&self) -> Option<&str> {
        self.cfg.bundle_id.as_deref()
    }

    /// The client GoTrue's web flow runs as.
    #[must_use]
    pub fn services_id(&self) -> Option<&str> {
        self.cfg.services_id.as_deref()
    }

    /// [`Apple::bundle_id`] for the native routes: None unless the app may show the button. The daily retry uses the other one, because
    /// tokens kept before the flag changed must still be revoked.
    #[must_use]
    pub fn native_bundle_id(&self) -> Option<&str> {
        self.bundle_id().filter(|_| self.cfg.ios)
    }

    /// Whether anybody can have signed in with Apple here. Stays true when only the flag is taken back.
    #[must_use]
    pub fn on_offer(&self) -> bool {
        self.cfg.flag_set || self.services_id().is_some() || self.bundle_id().is_some()
    }

    /// Apple's client secret for `sub`, a JWT that lives five minutes.
    fn mint_client_secret(&self, sub: &str, now_ms: i64) -> Result<String, NoSecret> {
        let cfg = &*self.cfg;
        let (Some(team), Some(kid), Some(key)) = (&cfg.team_id, &cfg.key_id, cfg.signing_key())
        else {
            return Err(NoSecret::Unconfigured);
        };
        if sub.is_empty() {
            return Err(NoSecret::Unconfigured);
        }
        let SigningKey::Ec(key) = key else {
            return Err(NoSecret::Unfit);
        };
        let iat = now_ms.div_euclid(1000);
        let exp = iat + CLIENT_SECRET_TTL_S;
        let claims =
            json!({ "iss": team, "iat": iat, "exp": exp, "aud": APPLE_ISSUER, "sub": sub });
        let part = |value: &Value| {
            let text = json::stringify(value).map_err(|_| NoSecret::Unfit)?;
            Ok(encode_url(text.as_bytes()))
        };
        let header = part(&json!({ "alg": "ES256", "kid": kid }))?;
        let signed = format!("{header}.{}", part(&claims)?);
        let signature = key
            .sign(&SystemRandom::new(), signed.as_bytes())
            .map_err(|_| NoSecret::Unfit)?;
        Ok(format!("{signed}.{}", encode_url(signature.as_ref())))
    }

    /// One question to Apple as `client`; `fields` follow the client's id and secret. A good answer without a readable body is still good.
    async fn call(
        &self,
        path: &str,
        client: &str,
        fields: &[(&str, &str)],
        time: Duration,
    ) -> Result<Value, AppleCallError> {
        let now = OffsetDateTime::now_utc().unix_timestamp() * 1000;
        let secret = self.mint_client_secret(client, now)?;
        let mut form = vec![("client_id", client), ("client_secret", secret.as_str())];
        form.extend_from_slice(fields);
        let call = Call::post(format!("{}{path}", self.cfg.apple))
            .form(&form)
            .header("content-type", "application/x-www-form-urlencoded")
            .header("accept", "application/json")
            // The form holds our secret and the person's token: neither goes where a redirect points.
            .redirects(Redirects::HandBack);
        let reply = self.http.send(call, Bounds::new(time, ANSWER)).await;
        let reply = reply.map_err(|_| AppleCallError::Network)?;
        let (ok, status) = (reply.ok(), reply.status());
        let body = reply.json().await.unwrap_or_default();
        if ok {
            return Ok(body);
        }
        Err(match body.get("error").and_then(Value::as_str) {
            _ if status >= 500 || status == 429 => AppleCallError::Server,
            Some("invalid_grant") => AppleCallError::InvalidGrant,
            Some("invalid_client") => AppleCallError::InvalidClient,
            _ => AppleCallError::Rejected,
        })
    }

    async fn ask_with_code(&self, client: &str, code: &str) -> Result<Value, AppleCallError> {
        // No `redirect_uri`: the native flow had none, and Apple refuses the code when one is sent.
        let fields = [("code", code), ("grant_type", "authorization_code")];
        self.call("/auth/token", client, &fields, CALL_LIMIT).await
    }

    /// Trades a code of the native flow for tokens.
    pub async fn exchange_code(
        &self,
        client: &str,
        code: &str,
    ) -> Result<Exchanged, AppleCallError> {
        let body = self.ask_with_code(client, code).await?;
        let text = |name: &str| body.get(name).and_then(Value::as_str);
        let payload = text("id_token").and_then(decode_jwt_payload);
        let sub = payload.as_ref().and_then(|payload| payload.get("sub"));
        Ok(Exchanged {
            refresh_token: text("refresh_token")
                .filter(|token| !token.is_empty())
                .map(str::to_owned),
            sub: sub.and_then(Value::as_str).map(str::to_owned),
        })
    }

    /// Asks with a code Apple never issued: `invalid_grant` shows that the client itself was accepted.
    ///
    /// # Errors
    /// The key cannot sign, so no question about any token can be asked: ⛔ the daily run must end before it counts attempts or gives up.
    pub async fn probe_client(&self, id: Option<&str>) -> Result<ProbeResult, UnfitKey> {
        let Some(id) = id.filter(|id| !id.is_empty()) else {
            return Ok(ProbeResult::Unconfigured);
        };
        if self.mint_client_secret(id, 0) == Err(NoSecret::Unfit) {
            return Err(UnfitKey);
        }
        Ok(match self.ask_with_code(id, "probe").await {
            Err(AppleCallError::InvalidGrant) => ProbeResult::Ok,
            Err(AppleCallError::InvalidClient) => ProbeResult::InvalidClient,
            Err(AppleCallError::Unconfigured) => ProbeResult::Unconfigured,
            Err(AppleCallError::Network | AppleCallError::Server) => ProbeResult::Unreachable,
            Ok(_) | Err(AppleCallError::Rejected) => ProbeResult::Unexpected,
        })
    }

    /// Whether a refresh token is still good. Apple allows it once a day for a token, so only the erasure and the retry ask. It is the
    /// only way to tell "revoked" from "nothing to revoke": revoking a dead token answers 200 too.
    async fn validate_refresh(
        &self,
        client: &str,
        token: &str,
        time: Duration,
    ) -> Result<(), AppleCallError> {
        let fields = [("grant_type", "refresh_token"), ("refresh_token", token)];
        let answer = self.call("/auth/token", client, &fields, time).await;
        answer.map(drop)
    }

    /// Revokes the token, and with it this person's authorization of eno.
    async fn revoke(
        &self,
        client: &str,
        token: &str,
        time: Duration,
    ) -> Result<(), AppleCallError> {
        let fields = [("token", token), ("token_type_hint", "refresh_token")];
        let answer = self.call("/auth/revoke", client, &fields, time).await;
        answer.map(drop)
    }

    // ── The sealed token: AES-256-GCM, bound to its row ──

    fn cipher(&self) -> Option<LessSafeKey> {
        let key = UnboundKey::new(&AES_256_GCM, self.cfg.token_key.as_ref()?).ok()?;
        Some(LessSafeKey::new(key))
    }

    /// `v1.<iv>.<tag>.<text>`; None without a key.
    fn seal(&self, token: &str, user: Uuid, client: &str) -> Option<String> {
        let mut iv = [0; NONCE_LEN];
        getrandom::fill(&mut iv).ok()?;
        self.seal_with(iv, token, user, client)
    }

    fn seal_with(
        &self,
        iv: [u8; NONCE_LEN],
        token: &str,
        user: Uuid,
        client: &str,
    ) -> Option<String> {
        let mut text = token.as_bytes().to_vec();
        let nonce = Iv::assume_unique_for_key(iv);
        let tag = self
            .cipher()?
            .seal_in_place_separate_tag(nonce, row_of(user, client), &mut text)
            .ok()?;
        let [iv, tag, text] = [&iv[..], tag.as_ref(), &text].map(encode_url);
        Some(format!("v1.{iv}.{tag}.{text}"))
    }

    /// The token; None without the key, for another row, or after any change. The tag must be whole: a short one is easy to forge.
    fn open(&self, sealed: &str, user: Uuid, client: &str) -> Option<String> {
        let parts: Vec<&str> = sealed.split('.').collect();
        let ["v1", iv, tag, text] = parts[..] else {
            return None;
        };
        if text.is_empty() {
            return None;
        }
        let iv: [u8; NONCE_LEN] = decode_lenient(iv).try_into().ok()?;
        let tag: [u8; 16] = decode_lenient(tag).try_into().ok()?;
        let mut text = decode_lenient(text);
        text.extend_from_slice(&tag);
        let nonce = Iv::assume_unique_for_key(iv);
        let cipher = self.cipher()?;
        let open = cipher.open_in_place(nonce, row_of(user, client), &mut text);
        open.ok().map(|text| String::from_utf8_lossy(text).into())
    }

    /// Keeps the refresh token of a sign-in, or replaces the one there is and makes its row active again. Best effort: the person signs in
    /// whatever this answers. It ends by itself, so a caller may stop waiting.
    pub async fn store_token(&self, db: &Db, t: StoreToken) -> Stored {
        let not_kept = |reason: &str, client: &str| {
            let context = json!({ "reason": reason, "client": client });
            warn("[auth] apple_token_not_kept", context);
        };
        let Some(sealed) = self.seal(&t.refresh_token, t.user_id, &t.client_id) else {
            not_kept("unconfigured", &t.client_id);
            return Stored::Unconfigured;
        };
        let client = t.client_id.clone();
        // Its two seconds for a connection and five in all are those TypeScript names.
        let kept = db.transaction(move |tx| {
            Box::pin(async move {
                lock_apple_sub(tx, &t.apple_sub, STORE_LOCK_WAIT).await?;
                sqlx::query(
                    "INSERT INTO public.apple_siwa_token (user_id, client_id, apple_sub, token_enc)
                     VALUES ($1, $2, $3, $4)
                     ON CONFLICT (user_id, client_id) DO UPDATE SET
                       apple_sub = EXCLUDED.apple_sub, token_enc = EXCLUDED.token_enc, updated_at = now(),
                       queued_at = NULL, next_attempt_at = NULL, attempts = 0, last_error = NULL",
                )
                .bind(t.user_id)
                .bind(&t.client_id)
                .bind(&t.apple_sub)
                .bind(&sealed)
                .execute(&mut **tx)
                .await?;
                Ok::<_, DbError>(())
            })
        });
        let Err(error) = kept.await else {
            return Stored::Stored;
        };
        let reason = if is_missing_table(&error) {
            "no_table"
        } else if error.kind() == DbErrorKind::LockNotAvailable {
            "busy"
        } else {
            "db"
        };
        not_kept(reason, &client);
        Stored::Failed
    }

    // ── GoTrue ──

    async fn gotrue_user(&self, user: Uuid) -> GoTrueUser {
        let Some((url, key)) = &self.cfg.gotrue else {
            return GoTrueUser::Unknown;
        };
        let call = Call::get(format!("{url}/auth/v1/admin/users/{user}"))
            .secret("apikey", key)
            .bearer(key);
        let bounds = Bounds::new(CALL_LIMIT, USER_ANSWER);
        let Ok(reply) = self.http.send(call, bounds).await else {
            return GoTrueUser::Unknown;
        };
        let (ok, status) = (reply.ok(), reply.status());
        let body = reply.text().await.unwrap_or_default();
        if is_gotrue_user_not_found(status, &body) {
            return GoTrueUser::Gone;
        }
        match json::parse(&body) {
            Ok(user @ (Value::Object(_) | Value::Array(_))) if ok => GoTrueUser::Found(user),
            _ => GoTrueUser::Unknown,
        }
    }

    /// Whether this account has an Apple identity, as GoTrue has it. A missing token row does not mean "no": keeping one is best effort.
    pub async fn identity_state(&self, user: Uuid) -> IdentityState {
        let GoTrueUser::Found(user) = self.gotrue_user(user).await else {
            return IdentityState::Unknown;
        };
        let provider = |of: &Value| of.get("provider").cloned().unwrap_or_default();
        let identities = user.get("identities").and_then(Value::as_array);
        let meta = user.get("app_metadata").unwrap_or(&Value::Null);
        let providers = meta.get("providers").and_then(Value::as_array);
        let mut named = identities
            .into_iter()
            .flatten()
            .map(provider)
            .chain(providers.into_iter().flatten().cloned())
            .chain([provider(meta)]);
        // GoTrue keeps the name as the sign-in request spelled it.
        let is_apple = |name: Value| {
            name.as_str()
                .is_some_and(|name| to_lower_case(trim(name)) == "apple")
        };
        if named.any(is_apple) {
            IdentityState::Apple
        } else if identities.is_some() || providers.is_some() {
            IdentityState::None
        } else {
            IdentityState::Unknown
        }
    }

    /// Whether this login still exists: from the table where it shows any row, else from GoTrue. A table that shows none counts as hidden,
    /// never as "everybody is gone".
    pub async fn auth_user_state(&self, db: &Db, user: Uuid) -> UserState {
        let seen: Result<(bool, bool), _> =
            sqlx::query_as("SELECT readable, present FROM public.apple_siwa_auth_user($1)")
                .bind(user)
                .fetch_one(db)
                .await;
        match seen {
            Ok((true, true)) => UserState::Present,
            Ok((true, false)) => UserState::Gone,
            _ => match self.gotrue_user(user).await {
                GoTrueUser::Found(_) => UserState::Present,
                GoTrueUser::Gone => UserState::Gone,
                GoTrueUser::Unknown => UserState::Unknown,
            },
        }
    }

    /// Queues active rows whose account is gone, however they got there: a sign-in can store a token while its account is being deleted.
    ///
    /// Candidates have no profile. Whoever is not confirmed gone is touched and so goes to the back: at most `limit` are looked at in one
    /// run, and nobody may stand in front of the others for good.
    pub async fn queue_orphaned_tokens(
        &self,
        db: &Db,
        limit: i64,
        deadline: Option<Instant>,
    ) -> Result<Orphans, DbError> {
        let candidates: Vec<Uuid> = sqlx::query_scalar(
            r#"SELECT t.user_id FROM public.apple_siwa_token t
               WHERE t.queued_at IS NULL AND NOT EXISTS (SELECT 1 FROM public."Profile" p WHERE p.id = t.user_id)
               GROUP BY t.user_id ORDER BY min(t.updated_at), t.user_id LIMIT $1"#,
        )
        .bind(limit)
        .fetch_all(db)
        .await?;
        let mut found = Orphans {
            candidates: candidates.len(),
            ..Orphans::default()
        };
        for user in candidates {
            if deadline.is_some_and(|deadline| Instant::now() > deadline) {
                break;
            }
            let state = self.auth_user_state(db, user).await;
            let write = db.clone();
            found.queued += db
                .run_to_end(async move { settle_candidate(&write, user, state).await })
                .await?;
            found.unconfirmed += usize::from(state == UserState::Unknown);
        }
        Ok(found)
    }

    // ── Revocation ──

    async fn check_stored_token(&self, row: &AppleTokenRow, time: Duration) -> Check {
        let token = self.open(&row.token_enc, row.user_id, &row.client_id);
        // An empty text counts as unreadable: there is nothing to ask about.
        let Some(token) = token.filter(|token| !token.is_empty()) else {
            return Check::Retry("undecryptable");
        };
        match self.validate_refresh(&row.client_id, &token, time).await {
            Ok(()) => Check::Valid(token),
            Err(AppleCallError::InvalidGrant) => Check::Dead,
            Err(error) => Check::Retry(error.as_str()),
        }
    }

    /// Settles the queued tokens of one account for one Apple ID, in one transaction that holds the Apple ID's lock from the first read to
    /// the last write, Apple's calls included.
    ///
    /// Every row is checked before the first is revoked: both clients share one authorization, so the first revoke kills the other token,
    /// which would then look dead for a person eno was in fact removed for.
    ///
    /// # Errors
    /// Only when the database fails. The rows are then as before: queued, for the next daily run.
    pub async fn settle_queued_tokens(
        &self,
        db: &Db,
        target: SettleTarget,
        opts: SettleOpts,
    ) -> Result<Vec<SettleOutcome>, DbError> {
        let options = TxOptions {
            limit: left(opts.deadline).map_or(SETTLE_LIMIT, |left| left + SETTLE_SLACK),
            wait: within(opts.deadline, SETTLE_WAIT),
            idle: Some(SETTLE_IDLE),
            ..TxOptions::default()
        };
        let apple = self.clone();
        db.transaction_with(options, move |tx| {
            Box::pin(async move { apple.settle(tx, &target, &opts).await })
        })
        .await
    }

    async fn settle(
        &self,
        tx: &mut Tx<'_>,
        target: &SettleTarget,
        opts: &SettleOpts,
    ) -> Result<Vec<SettleOutcome>, DbError> {
        // What the deadline leaves now, after the wait for a connection. Postgres takes 0 for "no limit"; `within` never gives it.
        let wait = match opts.deadline {
            Some(_) => within(opts.deadline, ERASURE_LOCK_WAIT),
            None => SETTLE_LOCK_WAIT,
        };
        lock_apple_sub(tx, &target.apple_sub, wait).await?;
        let mut rows: Vec<AppleTokenRow> = sqlx::query_as(
            "SELECT user_id, client_id, apple_sub, token_enc, queued_at, attempts, last_error FROM public.apple_siwa_token
             WHERE user_id = $1 AND apple_sub = $2 AND queued_at IS NOT NULL ORDER BY client_id",
        )
        .bind(target.user_id)
        .bind(&target.apple_sub)
        .fetch_all(&mut **tx)
        .await?;
        rows.retain(|row| target.client_ids.contains(&row.client_id));
        let mut out: Vec<SettleOutcome> = Vec::new();
        for client in &target.client_ids {
            let known = rows.iter().any(|row| row.client_id == *client)
                || out.iter().any(|seen| seen.client_id == *client);
            if !known {
                out.push(settled(client, Settled::Skipped));
            }
        }
        if rows.is_empty() {
            return Ok(out);
        }
        let now = OffsetDateTime::now_utc();
        let give_up = opts.give_up_after_ms.map(time::Duration::milliseconds);
        let expired = |row: &AppleTokenRow| match (give_up, row.queued_at) {
            (Some(give_up), Some(at)) => now - at >= give_up,
            _ => false,
        };

        if opts.live_check {
            let (live, active): (bool, bool) = sqlx::query_as(
                r#"SELECT EXISTS (SELECT 1 FROM public.apple_siwa_token t JOIN public."Profile" p ON p.id = t.user_id
                                  WHERE t.apple_sub = $1 AND t.queued_at IS NULL),
                          EXISTS (SELECT 1 FROM public.apple_siwa_token t WHERE t.apple_sub = $1 AND t.queued_at IS NULL)"#,
            )
            .bind(&target.apple_sub)
            .fetch_one(&mut **tx)
            .await?;
            let held = if live {
                Some(true)
            } else {
                held_elsewhere(tx, &target.apple_sub, target.user_id).await?
            };
            if held == Some(true) {
                for row in &rows {
                    drop_row(tx, row).await?;
                    out.push(settled(&row.client_id, Settled::Dropped));
                }
                return Ok(out);
            }
            if held.is_none() {
                warn("[auth] apple_identity_unverified", json!({}));
            }
            if active {
                // An account that can be told neither living nor gone.
                for row in &rows {
                    let outcome = later(tx, row, "deferred_active", false, expired(row)).await?;
                    out.push(settled(&row.client_id, outcome));
                }
                return Ok(out);
            }
        }

        let mut checked = Vec::with_capacity(rows.len());
        for row in &rows {
            let check = if opts.refused_clients.contains(&row.client_id) {
                Check::Retry(AppleCallError::InvalidClient.as_str())
            } else if let Some(time) = call_time(opts.deadline) {
                self.check_stored_token(row, time).await
            } else {
                Check::Retry(DEADLINE)
            };
            checked.push((row, check));
        }
        for (row, check) in checked {
            let asked = !matches!(check, Check::Retry(DEADLINE));
            let done = match check {
                Check::Valid(token) => match call_time(opts.deadline) {
                    None => Err(DEADLINE),
                    Some(time) => match self.revoke(&row.client_id, &token, time).await {
                        Ok(()) => Ok(Settled::Revoked),
                        Err(AppleCallError::InvalidGrant) => Ok(Settled::Manual),
                        Err(error) => Err(error.as_str()),
                    },
                },
                Check::Dead => Ok(Settled::Manual),
                Check::Retry(error) => Err(error),
            };
            let outcome = match done {
                Ok(outcome) => {
                    drop_row(tx, row).await?;
                    outcome
                }
                Err(error) => later(tx, row, error, asked, expired(row)).await?,
            };
            out.push(settled(&row.client_id, outcome));
        }
        Ok(out)
    }
}

/// A ciphertext copied to another account's row, or another client's, does not open.
fn row_of(user: Uuid, client: &str) -> Aad<String> {
    Aad::from(format!("eno:apple-siwa-token:v1:{user}:{client}"))
}

fn settled(client: &str, outcome: Settled) -> SettleOutcome {
    SettleOutcome {
        client_id: client.to_owned(),
        outcome,
    }
}

fn left(deadline: Option<Instant>) -> Option<Duration> {
    deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()))
}

/// At most `cap`, at most what the deadline leaves, and never under a tenth of a second.
fn within(deadline: Option<Instant>, cap: Duration) -> Duration {
    left(deadline)
        .map_or(cap, |left| left.min(cap))
        .max(Duration::from_millis(100))
}

/// How long the next call to Apple may take; None when it is not worth starting.
fn call_time(deadline: Option<Instant>) -> Option<Duration> {
    match left(deadline) {
        None => Some(CALL_LIMIT),
        Some(left) => (left >= MIN_CALL).then(|| left.min(CALL_LIMIT)),
    }
}

/// GoTrue's own "no such user", never just any 404: a gateway without the route says 404 too, and reading that as "gone" would revoke a
/// living account's token.
#[must_use]
pub fn is_gotrue_user_not_found(status: u16, body: &str) -> bool {
    // A body read from an answer has lost its byte-order mark, as `response.json()` drops it.
    let body = body.strip_prefix('\u{feff}').unwrap_or(body);
    let said = |body: &Value, name| body.get(name).is_some_and(|word| word == "user_not_found");
    status == 404
        && json::parse(body).is_ok_and(|body| said(&body, "error_code") || said(&body, "code"))
}

// ── The table ──

#[derive(Clone, PartialEq, sqlx::FromRow)]
pub struct AppleTokenRow {
    pub user_id: Uuid,
    pub client_id: String,
    pub apple_sub: String,
    pub token_enc: String,
    pub queued_at: Option<OffsetDateTime>,
    pub attempts: i16,
    pub last_error: Option<String>,
}

/// Its token is encrypted; it still has no place in a log.
impl fmt::Debug for AppleTokenRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppleTokenRow").finish_non_exhaustive()
    }
}

/// Which row the erasure hands to the revocation after its commit.
#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct QueuedKey {
    pub user_id: Uuid,
    pub client_id: String,
    pub apple_sub: String,
}

#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct Dropped {
    pub user_id: Uuid,
    pub client_id: String,
    pub attempts: i16,
}

async fn lock_apple_sub(tx: &mut Tx<'_>, sub: &str, wait: Duration) -> Result<(), DbError> {
    sqlx::query("SELECT set_config('lock_timeout', $1, true)")
        .bind(millis(wait))
        .execute(&mut **tx)
        .await?;
    // The TypeScript app takes the same one.
    tx.lock(&LockKey::text(format!("apple-siwa:{sub}"))).await
}

/// Every write of a settle names the token it read, so a row that changed meanwhile is left alone.
async fn drop_row(tx: &mut Tx<'_>, row: &AppleTokenRow) -> Result<(), DbError> {
    sqlx::query(
        "DELETE FROM public.apple_siwa_token
         WHERE user_id = $1 AND client_id = $2 AND token_enc = $3 AND queued_at IS NOT NULL",
    )
    .bind(row.user_id)
    .bind(&row.client_id)
    .bind(&row.token_enc)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Not settled now: again a day later, or, past the give-up, gone. `asked`: Apple was asked, or would have been.
async fn later(
    tx: &mut Tx<'_>,
    row: &AppleTokenRow,
    error: &'static str,
    asked: bool,
    expired: bool,
) -> Result<Settled, DbError> {
    if expired {
        drop_row(tx, row).await?;
        let attempts = i32::from(row.attempts) + i32::from(asked);
        return Ok(Settled::GaveUp { error, attempts });
    }
    sqlx::query(
        "UPDATE public.apple_siwa_token
         SET next_attempt_at = now() + interval '1 day', attempts = attempts + $4, last_error = $5, updated_at = now()
         WHERE user_id = $1 AND client_id = $2 AND token_enc = $3 AND queued_at IS NOT NULL",
    )
    .bind(row.user_id)
    .bind(&row.client_id)
    .bind(&row.token_enc)
    .bind(i16::from(asked))
    .bind(error)
    .execute(&mut **tx)
    .await?;
    Ok(if asked {
        Settled::Retried { error }
    } else {
        Settled::Deferred
    })
}

/// Whether GoTrue says a living account holds this Apple ID: another one, or this one again with a profile. None when its table cannot be
/// read. Keeping a token is best effort, so a new account can hold the Apple ID without a row of ours, and revoking the old token would
/// take its authorization too.
async fn held_elsewhere(tx: &mut Tx<'_>, sub: &str, user: Uuid) -> Result<Option<bool>, DbError> {
    // A read that fails must not end the settle. The lock and its time limit survive the way back.
    sqlx::query("SAVEPOINT apple_siwa_identity")
        .execute(&mut **tx)
        .await?;
    match identity_row(tx, sub, user).await {
        Ok((_, true)) => Ok(Some(true)),
        Ok((visible, false)) => Ok(visible.then_some(false)),
        Err(_) => {
            sqlx::query("ROLLBACK TO SAVEPOINT apple_siwa_identity")
                .execute(&mut **tx)
                .await?;
            Ok(None)
        }
    }
}

async fn identity_row(tx: &mut Tx<'_>, sub: &str, user: Uuid) -> Result<(bool, bool), sqlx::Error> {
    let seen = sqlx::query_as("SELECT visible, held FROM public.apple_siwa_identity($1, $2)")
        .bind(sub)
        .bind(user)
        .fetch_one(&mut **tx)
        .await?;
    sqlx::query("RELEASE SAVEPOINT apple_siwa_identity")
        .execute(&mut **tx)
        .await?;
    Ok(seen)
}

/// The write for one candidate of [`Apple::queue_orphaned_tokens`]; the rows it queued.
async fn settle_candidate(db: &Db, user: Uuid, state: UserState) -> Result<u64, DbError> {
    if state == UserState::Gone {
        // Due now: these were never tried.
        let queued = sqlx::query(
            r#"UPDATE public.apple_siwa_token
               SET queued_at = now(), next_attempt_at = now(), last_error = COALESCE(last_error, 'orphaned'), updated_at = now()
               WHERE user_id = $1 AND queued_at IS NULL AND NOT EXISTS (SELECT 1 FROM public."Profile" p WHERE p.id = $1)"#,
        )
        .bind(user)
        .execute(db.one_write())
        .await?;
        return Ok(queued.rows_affected());
    }
    sqlx::query("UPDATE public.apple_siwa_token SET updated_at = now() WHERE user_id = $1 AND queued_at IS NULL")
        .bind(user)
        .execute(db.one_write())
        .await?;
    Ok(0)
}

async fn table_present<'c>(on: impl Executor<'c, Database = Postgres>) -> Result<bool, DbError> {
    let present = "SELECT to_regclass('public.apple_siwa_token') IS NOT NULL";
    Ok(sqlx::query_scalar(present).fetch_one(on).await?)
}

/// False until `scripts/apple-siwa-ddl.mjs` has run on this database.
pub async fn token_table_present(db: &Db) -> Result<bool, DbError> {
    table_present(db).await
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ErasureQueue {
    pub keys: Vec<QueuedKey>,
    pub missing_table: bool,
    /// Nothing was queued: call [`queue_unsettled_tokens`] after the commit.
    pub failed: bool,
}

/// Queues the account's active tokens **inside the erasure's own transaction**: from its commit on the daily retry owns them, whatever
/// becomes of the process. Due in a day, because the erasure tries them itself right after the commit.
///
/// # Errors
/// Apple never fails an erasure: a failed statement is rolled back and answers `failed`. Only a transaction that is itself gone is an error.
pub async fn queue_tokens_for_erasure(
    tx: &mut Tx<'_>,
    user: Uuid,
) -> Result<ErasureQueue, DbError> {
    sqlx::query("SAVEPOINT apple_siwa_erasure")
        .execute(&mut **tx)
        .await?;
    match queue_active(tx, user).await {
        Ok(Some(keys)) => Ok(ErasureQueue {
            keys,
            ..ErasureQueue::default()
        }),
        Ok(None) => {
            warn("[auth] apple_token_table_missing", json!({}));
            Ok(ErasureQueue {
                missing_table: true,
                ..ErasureQueue::default()
            })
        }
        Err(error) => {
            let error = ErrorInfo {
                name: Some("DbError".to_owned()),
                message: error.to_string(),
                stack: None,
            };
            let op = json!("apple-siwa.queueTokensForErasure");
            log_error(error, Map::from_iter([("op".to_owned(), op)]));
            sqlx::query("ROLLBACK TO SAVEPOINT apple_siwa_erasure")
                .execute(&mut **tx)
                .await?;
            Ok(ErasureQueue {
                failed: true,
                ..ErasureQueue::default()
            })
        }
    }
}

/// None without a table.
async fn queue_active(tx: &mut Tx<'_>, user: Uuid) -> Result<Option<Vec<QueuedKey>>, DbError> {
    let mut keys = None;
    if table_present(&mut **tx).await? {
        let queued = sqlx::query_as(
            "UPDATE public.apple_siwa_token
             SET queued_at = now(), next_attempt_at = now() + interval '1 day', last_error = COALESCE(last_error, 'erased'), updated_at = now()
             WHERE user_id = $1 AND queued_at IS NULL RETURNING user_id, client_id, apple_sub",
        );
        keys = Some(queued.bind(user).fetch_all(&mut **tx).await?);
    }
    sqlx::query("RELEASE SAVEPOINT apple_siwa_erasure")
        .execute(&mut **tx)
        .await?;
    Ok(keys)
}

/// Queues whatever is still active of this account, outside a transaction: after the erasure's commit when the hand-over inside it failed,
/// and after GoTrue deleted the login, for a sign-in that stored a token meanwhile.
pub async fn queue_unsettled_tokens(db: &Db, user: Uuid) -> Result<Vec<QueuedKey>, DbError> {
    let write = db.clone();
    db.run_to_end(async move {
        let keys = sqlx::query_as(
            "UPDATE public.apple_siwa_token
             SET queued_at = now(), next_attempt_at = now() + interval '1 day', last_error = COALESCE(last_error, 'unsettled'), updated_at = now()
             WHERE user_id = $1 AND queued_at IS NULL RETURNING user_id, client_id, apple_sub",
        );
        Ok(keys.bind(user).fetch_all(write.one_write()).await?)
    })
    .await
}

/// Whether the daily retry still holds rows of this account. None: cannot tell.
pub async fn has_queued_tokens(db: &Db, user: Uuid) -> Option<bool> {
    let ask = async {
        if !token_table_present(db).await? {
            return Ok(false);
        }
        let queued = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM public.apple_siwa_token WHERE user_id = $1 AND queued_at IS NOT NULL)",
        );
        Ok(queued.bind(user).fetch_one(db).await?)
    };
    ask.await
        .inspect_err(|error: &DbError| {
            let context = json!({ "code": code_of(error) });
            warn("[auth] apple_queue_unreadable", context);
        })
        .ok()
}

/// Drops the rows queued longer than this and answers them for the log. For the days Apple cannot be reached, when no settle gives up.
pub async fn drop_stale_queued(db: &Db, max_age_ms: i64) -> Vec<Dropped> {
    let write = db.clone();
    let dropped = db.run_to_end(async move {
        let rows = sqlx::query_as(
            "DELETE FROM public.apple_siwa_token
             WHERE queued_at IS NOT NULL AND queued_at < now() - make_interval(secs => $1::float8 / 1000)
             RETURNING user_id, client_id, attempts",
        );
        Ok::<_, DbError>(rows.bind(max_age_ms).fetch_all(write.one_write()).await?)
    });
    dropped.await.unwrap_or_else(|error| {
        let missing = is_missing_table(&error);
        let context = json!({ "reason": if missing { "no_table" } else { "db" } });
        warn("[auth] apple_stale_drop_failed", context);
        Vec::new()
    })
}

/// How long the oldest queued row has waited; None when nothing is queued. An error is not "nothing waits": the caller turns it red.
pub async fn oldest_queued_ms(db: &Db) -> Result<Option<f64>, DbError> {
    let age: Option<f64> = sqlx::query_scalar(
        "SELECT (EXTRACT(EPOCH FROM (now() - min(queued_at))) * 1000)::float8 FROM public.apple_siwa_token WHERE queued_at IS NOT NULL",
    )
    .fetch_one(db)
    .await?;
    Ok(age.filter(|age| age.is_finite()))
}

/// The queued rows that are due, oldest first. `limit` counts units, an account with an Apple ID, and every queued row of a unit comes:
/// settled one by one, the first revoke would make the other look dead.
///
/// Due within two hours counts as due. The timer starts a few minutes earlier or later each day, and to the second a row would be missed
/// every other day.
pub async fn due_revocations(db: &Db, limit: i64) -> Result<Vec<AppleTokenRow>, DbError> {
    let rows = sqlx::query_as(
        "WITH due AS (
           SELECT user_id, apple_sub, min(next_attempt_at) AS first_due FROM public.apple_siwa_token
           WHERE queued_at IS NOT NULL AND next_attempt_at <= now() + interval '2 hours'
           GROUP BY user_id, apple_sub ORDER BY first_due, user_id, apple_sub LIMIT $1
         )
         SELECT t.user_id, t.client_id, t.apple_sub, t.token_enc, t.queued_at, t.attempts, t.last_error
         FROM public.apple_siwa_token t JOIN due d ON d.user_id = t.user_id AND d.apple_sub = t.apple_sub
         WHERE t.queued_at IS NOT NULL ORDER BY d.first_due, t.user_id, t.apple_sub, t.client_id",
    );
    Ok(rows.bind(limit).fetch_all(db).await?)
}

// ── GoTrue's tables ──

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeProvider {
    /// In small letters.
    pub provider: String,
    pub user_id: Option<Uuid>,
}

/// Which provider a sign-in code came from, by GoTrue's own record. The `?p=apple` of the callback proves nothing: anybody can write it,
/// and Google's token would be kept as Apple's. Ask before the code is exchanged, which deletes the record. None, so keep nothing, on any
/// doubt.
pub async fn pkce_code_provider(db: &Db, code: &str) -> Option<CodeProvider> {
    if code.is_empty() || utf16_len(code) > 512 {
        return None;
    }
    let ask = "SELECT provider_type, user_id FROM public.apple_siwa_code_provider($1)";
    let rows: Result<Vec<(Option<String>, Option<Uuid>)>, _> =
        sqlx::query_as(ask).bind(code).fetch_all(db).await;
    let rows = rows.map_err(DbError::from).inspect_err(|error| {
        let context = json!({ "code": code_of(error) });
        warn("[auth] apple_flow_state_unreadable", context);
    });
    match rows.ok()?.as_slice() {
        [(Some(provider), user_id)] if !provider.is_empty() => Some(CodeProvider {
            provider: to_lower_case(provider),
            user_id: *user_id,
        }),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthTableRead {
    Readable,
    #[default]
    Unreadable,
}

/// A part of the daily run's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthTablesProbe {
    pub flow_state: AuthTableRead,
    pub identities: AuthTableRead,
    pub users: AuthTableRead,
    /// The SQLSTATE when the probe itself could not run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Whether the reads above see GoTrue's tables. Each of them says "cannot tell" when it does not and goes on safely, so only this shows
/// that a right was lost.
///
/// `apple_siwa_auth_tables` answers for `postgres`. ⛔ Whether this login may call the reader of a table is asked beside it: without that
/// right a settle cannot see that a living account holds the Apple ID, and would revoke its authorization. A reader that is not there
/// gives null.
pub async fn probe_auth_tables(db: &Db) -> AuthTablesProbe {
    let mut out = AuthTablesProbe::default();
    let rows: Result<Vec<(String, Option<bool>)>, _> =
        sqlx::query_as(
            "SELECT t.name, t.readable AND has_function_privilege(to_regprocedure(r.reader), 'EXECUTE')
             FROM public.apple_siwa_auth_tables() t
             JOIN (VALUES ('flow_state', 'public.apple_siwa_code_provider(text)'),
                          ('identities', 'public.apple_siwa_identity(text, uuid)'),
                          ('users', 'public.apple_siwa_auth_user(uuid)')) AS r(name, reader) ON r.name = t.name",
        )
        .fetch_all(db)
        .await;
    match rows.map_err(DbError::from) {
        Ok(rows) => {
            for (name, _) in rows.iter().filter(|(_, readable)| *readable == Some(true)) {
                match name.as_str() {
                    "flow_state" => out.flow_state = AuthTableRead::Readable,
                    "identities" => out.identities = AuthTableRead::Readable,
                    "users" => out.users = AuthTableRead::Readable,
                    _ => {}
                }
            }
        }
        Err(error) => out.error = Some(code_of(&error)),
    }
    out
}

#[cfg(test)]
#[path = "apple_siwa_tests.rs"]
pub(crate) mod tests;
