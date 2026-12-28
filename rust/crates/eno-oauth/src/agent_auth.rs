//! `src/lib/api/agent-auth.ts`: how an AI agent that knows only its person's email comes to a grant for that person's shop (the `service_auth`
//! ceremony of auth.md, shaped like the device flow of RFC 8628).
//!
//! 1. The agent registers the email and gets a claim token and a code of six digits.
//! 2. The person opens `/oauth/agent` themselves, signed in, types the code and presses Allow: a pending grant.
//! 3. The agent asks the token endpoint with its claim token until the grant turns live, once, and gets an `identity_assertion`, which it
//!    exchanges for access tokens until the grant ends.
//!
//! ⛔ The address of that page carries nothing: a link with the code in it would let a stranger connect their agent by one tap. And a code is
//! looked up only among those made for the person's own email, so a guessed one connects an agent to nobody but the guesser.
//!
//! The state is in `kv_store` for half an hour. When it is lost the agent starts again. The email is kept as a hash only.
//!
//! Every `now` is a time in whole seconds.
#![warn(unused, clippy::all)]

use std::{fmt, sync::Arc, time::Duration};

use eno_base::edition::Edition;
use eno_core::cx::{Cx, Error};
use eno_db::{DbError, DbTime, Kv, cuid};
use eno_session::agent_actor::AgentActor;
use js_compat::{
    base64::encode_url,
    text::{is_space, to_lower_case, trim, utf16_len},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    auth::{end_grant, hash_api_key, hex, touch},
    oauth::{OAuth, random, same, words},
    oauth_grant::{
        DEFAULT_SIGN_IN_SCOPES, GRANT_MAX_AGE_SECONDS, Grants, Refusal, labelled_hash, pending_at,
    },
};

pub const REGISTRATION_TTL_SECONDS: i64 = 30 * 60;
pub const ATTEMPT_TTL_SECONDS: i64 = 10 * 60;
pub const POLL_INTERVAL_SECONDS: i64 = 5;
/// Codes of one registration.
pub const MAX_ATTEMPTS: i64 = 3;
/// How long the confirmation on `/oauth/agent` can be answered.
pub const AGENT_TICKET_TTL_SECONDS: i64 = 10 * 60;
/// Registrations an hour. Hosted agents share few addresses.
pub const IDENTITY_RATE_PER_IP: i64 = 120;
/// Codes a person may try in ten minutes.
pub const CODE_TRIES_PER_PROFILE: i64 = 10;

pub const CLAIM_GRANT: &str = "urn:workos:agent-auth:grant-type:claim";
pub const JWT_BEARER_GRANT: &str = "urn:ietf:params:oauth:grant-type:jwt-bearer";

pub const IDENTITY_PATH: &str = "/api/agent/identity";
pub const CLAIM_PATH: &str = "/api/agent/identity/claim";
pub const VERIFICATION_PATH: &str = "/oauth/agent";

const CLAIM_TOKEN_PREFIX: &str = "clm_";
const ASSERTION_PREFIX: &str = "eno_ia_";

// ── Who calls a route ──

/// The caller of a route that says `agent: true`: the person, or an agent the MCP server let in for them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Caller {
    Person(Uuid),
    Agent(AgentActor),
}

impl Caller {
    /// Whose account it is.
    #[must_use]
    pub fn id(&self) -> Uuid {
        match self {
            Self::Person(id) => *id,
            Self::Agent(agent) => agent.profile_id,
        }
    }

    /// An agent has a budget of its own: it must not use up the person's.
    #[must_use]
    pub fn limit_key(&self) -> String {
        match self {
            Self::Person(id) => id.to_string(),
            Self::Agent(agent) => format!("agent:{}", agent.profile_id),
        }
    }

    /// `Limit::strict` for this caller, where the route itself says `route`.
    #[must_use]
    pub fn strict(&self, route: bool) -> bool {
        route || matches!(self, Self::Agent(_))
    }
}

// ── What the ceremony answers ──

/// What an access token is made of. `seller_id` and `profile_id` are texts there too.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTokens {
    pub key_id: String,
    pub seller_id: String,
    pub profile_id: String,
    pub scopes: Vec<String>,
}

/// A grant that has just turned live.
#[derive(Clone, PartialEq)]
pub struct Collected {
    pub grant: AgentTokens,
    /// The agent shows it again and again, until the grant ends: it does not rotate.
    pub identity_assertion: String,
    /// In seconds.
    pub assertion_expires: i64,
}

/// Its secret must not reach a log.
impl fmt::Debug for Collected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Collected").finish_non_exhaustive()
    }
}

fn refused<T>(error: &'static str, description: &str) -> Result<T, Refusal> {
    Err(Refusal {
        error,
        description: description.to_owned(),
    })
}

fn invalid_grant<T>(description: &str) -> Result<T, Refusal> {
    refused("invalid_grant", description)
}

/// `{ ok: false, … }` of [`reissue_attempt`].
fn no_attempt(status: u16, error: &str, message: &str) -> Value {
    json!({ "ok": false, "status": status, "error": error, "message": message })
}

// ── What is stored ──

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Registration {
    iss: String,
    email_hash: String,
    claim_hash: String,
    created_at: i64,
    exp: i64,
}

impl Registration {
    /// What is left of it. A lifetime of nothing would keep the row for ever.
    fn rest(&self, now: i64) -> Option<Duration> {
        lifetime((self.exp - now).max(1))
    }
}

/// The newest attempt. Only its code works.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attempt {
    n: i64,
    code_hash: String,
    exp: i64,
}

/// What a code leads to.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodeIndex {
    reg_id: String,
    n: i64,
}

/// Allow or Cancel. The first one written is the answer, so two tabs cannot give two.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    allow: bool,
    /// With `allow`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key_id: Option<String>,
}

/// An attempt that can still be answered.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenAttempt {
    reg_id: String,
    n: i64,
    requested_at: i64,
}

fn lifetime(seconds: i64) -> Option<Duration> {
    u64::try_from(seconds).ok().map(Duration::from_secs)
}

fn at(seconds: i64) -> DbTime {
    DbTime::from_millis(seconds.saturating_mul(1000)).unwrap_or_else(DbTime::now)
}

// ── Words and secrets ──

/// An email as we compare it, `None` for what cannot be one: trimmed, in lower case, at most 254 characters.
#[must_use]
pub fn normalise_email(raw: &Value) -> Option<String> {
    let email = to_lower_case(trim(raw.as_str()?));
    let (name, host) = email.split_once('@')?;
    // `/^[^\s@]+@[^\s@]+\.[^\s@]+$/`: a dot with something on both sides.
    let dot_inside = host
        .match_indices('.')
        .any(|(i, _)| i > 0 && i + 1 < host.len());
    let plausible = !name.is_empty() && dot_inside && !host.contains('@');
    (plausible && !email.contains(is_space) && utf16_len(&email) <= 254).then_some(email)
}

fn hash_of_email(email: &str) -> String {
    labelled_hash("agent-email", email)
}

/// A text, to be compared with the one a registration keeps.
#[must_use]
pub fn email_hash(email: &str) -> Value {
    hash_of_email(email).into()
}

fn hash_of_code(code: &str) -> String {
    labelled_hash("agent-code", code)
}

fn hash_of_claim(token: &str) -> String {
    labelled_hash("agent-claim", token)
}

fn hash_of_assertion(assertion: &str) -> String {
    labelled_hash("eno-ia", assertion)
}

/// 43 characters.
fn secret() -> String {
    encode_url(&random::<32>())
}

/// Six digits, all equally likely.
fn user_code() -> String {
    /// The largest multiple of a million in 32 bits: what is above it would favour the low codes.
    const FAIR: u32 = 4_294_000_000;
    loop {
        let drawn = u32::from_be_bytes(random());
        if drawn < FAIR {
            return format!("{:06}", drawn % 1_000_000);
        }
    }
}

/// The id in `<prefix><id>_<43 characters>`, unless the text is of another shape.
fn id_in<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let (id, secret) = text.strip_prefix(prefix)?.split_once('_')?;
    let url_safe = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
    (secret.len() == 43 && secret.bytes().all(url_safe)).then_some(id)
}

/// The registration a claim token names.
fn claimed_registration(token: &str) -> Option<&str> {
    id_in(token, CLAIM_TOKEN_PREFIX).filter(|id| {
        id.len() == 20
            && id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// The row an assertion names.
fn asserted_row(assertion: &str) -> Option<&str> {
    id_in(assertion, ASSERTION_PREFIX).filter(|id| {
        (20..=40).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}

// ── The ceremony ──

/// The ceremony of one site.
#[derive(Clone)]
struct Ceremony {
    grants: Grants,
    /// In every key: two sites on one database must not meet.
    tag: String,
}

impl Ceremony {
    fn new(cx: &Cx) -> Result<Self, Error> {
        let issuer = cx.config.get("NEXT_PUBLIC_APP_URL");
        let issuer = issuer.ok_or_else(|| Error::Other("NEXT_PUBLIC_APP_URL is not set".into()))?;
        // Nothing is signed here, so it needs no key.
        let oauth = OAuth::new(issuer, None);
        let mut tag = hash_api_key(oauth.issuer());
        tag.truncate(8);
        Ok(Self {
            grants: Grants {
                db: cx.db.clone(),
                fetch: cx.fetch.clone(),
                oauth: Arc::new(oauth),
            },
            tag,
        })
    }

    fn kv(&self) -> Kv<'_> {
        self.grants.db.kv()
    }

    fn issuer(&self) -> &str {
        self.grants.oauth.issuer()
    }

    fn key(&self, kind: &str, name: &str) -> String {
        format!("agent:{}:{kind}:{name}", self.tag)
    }

    fn code_key(&self, email_hash: &str, code_hash: &str) -> String {
        self.key("code", &format!("{email_hash}:{code_hash}"))
    }

    async fn answer(&self, reg_id: &str) -> Result<Option<Answer>, DbError> {
        self.kv().get(&self.key("answer", reg_id)).await
    }

    /// `false` when there was an answer before.
    async fn give_answer(&self, reg_id: &str, answer: &Answer) -> Result<bool, DbError> {
        let ttl = lifetime(REGISTRATION_TTL_SECONDS);
        let key = self.key("answer", reg_id);
        self.kv().set_if_absent(&key, answer, ttl).await
    }

    /// Counted in one step: two at the same time never get the same number, and so never two codes that work.
    async fn next_number(&self, id: &str, reg: &Registration, now: i64) -> Result<i64, DbError> {
        let key = self.key("n", id);
        self.kv().incr_by(&key, 1, reg.rest(now)).await
    }

    /// A new code, for the agent to show its person. `None` when five draws in a row were codes that wait for the same email.
    async fn new_attempt(
        &self,
        reg_id: &str,
        reg: &Registration,
        n: i64,
        now: i64,
    ) -> Result<Option<Value>, DbError> {
        for _ in 0..5 {
            let code = user_code();
            let code_hash = hash_of_code(&code);
            let index = CodeIndex {
                reg_id: reg_id.to_owned(),
                n,
            };
            let key = self.code_key(&reg.email_hash, &code_hash);
            let ttl = lifetime(ATTEMPT_TTL_SECONDS);
            if !self.kv().set_if_absent(&key, &index, ttl).await? {
                continue;
            }
            let attempt = Attempt {
                n,
                code_hash,
                exp: now + ATTEMPT_TTL_SECONDS,
            };
            let key = self.key("att", reg_id);
            self.kv().set(&key, &attempt, reg.rest(now)).await?;
            return Ok(Some(json!({
                "user_code": code,
                "verification_uri": format!("{}{VERIFICATION_PATH}", self.issuer()),
                "expires_in": ATTEMPT_TTL_SECONDS,
                "interval": POLL_INTERVAL_SECONDS,
            })));
        }
        Ok(None)
    }

    async fn register(&self, email: &str, now: i64) -> Result<Option<Value>, DbError> {
        let reg_id = hex(&random::<10>());
        let claim_token = format!("{CLAIM_TOKEN_PREFIX}{reg_id}_{}", secret());
        let reg = Registration {
            iss: self.issuer().to_owned(),
            email_hash: hash_of_email(email),
            claim_hash: hash_of_claim(&claim_token),
            created_at: now,
            exp: now + REGISTRATION_TTL_SECONDS,
        };
        // ⛔ No longer than the registration: the privacy page promises that the hash of the email is gone within the hour.
        let ttl = lifetime(REGISTRATION_TTL_SECONDS);
        let key = self.key("reg", &reg_id);
        if !self.kv().set_if_absent(&key, &reg, ttl).await? {
            return Ok(None);
        }
        let n = self.next_number(&reg_id, &reg, now).await?;
        let claim = self.new_attempt(&reg_id, &reg, n, now).await?;
        Ok(claim.map(|claim| {
            json!({
                "registration_id": format!("reg_{reg_id}"),
                "registration_type": "service_auth",
                "claim_url": CLAIM_PATH,
                "claim_token": claim_token,
                "claim_token_expires": at(reg.exp),
                "post_claim_scopes": DEFAULT_SIGN_IN_SCOPES,
                "claim": claim,
            })
        }))
    }

    /// The living registration of this claim token.
    async fn registration(
        &self,
        claim_token: &str,
        now: i64,
    ) -> Result<Option<(String, Registration)>, DbError> {
        let Some(id) = claimed_registration(claim_token) else {
            return Ok(None);
        };
        let reg: Option<Registration> = self.kv().get(&self.key("reg", id)).await?;
        let reg = reg.filter(|reg| {
            reg.iss == self.issuer()
                && same(&reg.claim_hash, &hash_of_claim(claim_token))
                && reg.exp > now
        });
        Ok(reg.map(|reg| (id.to_owned(), reg)))
    }

    async fn reissue(&self, claim_token: &str, email: &Value, now: i64) -> Result<Value, DbError> {
        let Some((reg_id, reg)) = self.registration(claim_token, now).await? else {
            let message = "This registration is unknown or has expired. Register again.";
            return Ok(no_attempt(400, "claim_expired", message));
        };
        let hash = normalise_email(email).map(|email| hash_of_email(&email));
        if !hash.is_some_and(|hash| same(&hash, &reg.email_hash)) {
            let message = "email must be the login_hint this registration was made with.";
            return Ok(no_attempt(400, "invalid_request", message));
        }
        if self.answer(&reg_id).await?.is_some() {
            let message = "This registration was already answered.";
            return Ok(no_attempt(400, "claimed_or_in_flight", message));
        }
        // Before the new one takes its place.
        let old: Option<Attempt> = self.kv().get(&self.key("att", &reg_id)).await?;
        let n = self.next_number(&reg_id, &reg, now).await?;
        if n > MAX_ATTEMPTS {
            let message = format!("At most {MAX_ATTEMPTS} codes per registration. Register again.");
            return Ok(no_attempt(400, "too_many_attempts", &message));
        }
        let Some(claim) = self.new_attempt(&reg_id, &reg, n, now).await? else {
            let message = "Try again in a moment.";
            return Ok(no_attempt(503, "temporarily_unavailable", message));
        };
        // The old code is refused already, by its number: this only tidies up.
        if let Some(old) = old {
            let key = self.code_key(&reg.email_hash, &old.code_hash);
            if let Err(error) = self.kv().delete(&key).await {
                tracing::error!(%error, "agent-auth.dropOldCode");
            }
        }
        Ok(json!({
            "ok": true,
            "body": {
                "registration_id": format!("reg_{reg_id}"),
                "claim_attempt_id": format!("cla_{reg_id}_{n}"),
                "status": "initiated",
                "expires_at": at(now + ATTEMPT_TTL_SECONDS),
                "claim_attempt": claim,
            },
        }))
    }

    async fn open(
        &self,
        reg_id: &str,
        n: f64,
        person_email_hash: &str,
        now: i64,
    ) -> Result<Option<OpenAttempt>, DbError> {
        let (reg_key, attempt_key) = (self.key("reg", reg_id), self.key("att", reg_id));
        let kv = self.kv();
        let (reg, attempt, answer) = tokio::try_join!(
            kv.get::<Registration>(&reg_key),
            kv.get::<Attempt>(&attempt_key),
            self.answer(reg_id)
        )?;
        let (Some(reg), Some(attempt), None) = (reg, attempt, answer) else {
            return Ok(None);
        };
        #[allow(clippy::cast_precision_loss)] // at most a few
        let is_newest = attempt.n as f64 == n;
        let open = is_newest
            && reg.iss == self.issuer()
            && reg.exp > now
            && attempt.exp > now
            && same(&reg.email_hash, person_email_hash);
        Ok(open.then(|| OpenAttempt {
            reg_id: reg_id.to_owned(),
            n: attempt.n,
            requested_at: reg.created_at,
        }))
    }

    async fn allow(
        &self,
        reg_id: &str,
        profile_id: Uuid,
        seller_id: &str,
        now: i64,
    ) -> Result<bool, DbError> {
        let db = &self.grants.db;
        if let Err(error) = self.clear_pending(now).await {
            tracing::error!(%error, "agent-auth.prunePending");
        }
        let (id, agent_prefix) = (cuid(), self.grants.oauth.agent_grant_prefix());
        sqlx::query(
            r#"INSERT INTO "ApiKey" (id, "sellerId", "profileId", name, prefix, "hashedKey", scopes, "revokedAt", "createdAt")
               VALUES ($1, $2, $3, 'AI agent (connection pending)', $4, $5, $6, $7, $8)"#,
        )
        .bind(&id)
        .bind(seller_id)
        .bind(profile_id)
        .bind(agent_prefix + &hex(&random::<4>()))
        // The hash of nothing anybody has.
        .bind(labelled_hash("eno-pending", &secret()))
        .bind(DEFAULT_SIGN_IN_SCOPES.join(" "))
        .bind(pending_at())
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?;
        let answer = Answer {
            allow: true,
            key_id: Some(id.clone()),
        };
        if !self.give_answer(reg_id, &answer).await? {
            let dropped = sqlx::query(r#"DELETE FROM "ApiKey" WHERE id = $1"#)
                .bind(id)
                .execute(db.one_write())
                .await;
            if let Err(error) = dropped {
                tracing::error!(%error, "agent-auth.dropLostRow");
            }
            return Ok(false);
        }
        if let Err(error) = self.notify(profile_id).await {
            tracing::error!(%error, "agent-auth.notice");
        }
        Ok(true)
    }

    /// Allowed grants that no agent collected, once nobody can ask for them any more.
    async fn clear_pending(&self, now: i64) -> Result<(), DbError> {
        sqlx::query(
            r#"DELETE FROM "ApiKey" WHERE starts_with(prefix, $1) AND "revokedAt" = $2 AND "lastUsedAt" IS NULL AND "createdAt" < $3"#,
        )
        .bind(self.grants.oauth.agent_grant_prefix())
        .bind(pending_at())
        .bind(at(now - REGISTRATION_TTL_SECONDS - 600))
        .execute(self.grants.db.one_write())
        .await?;
        Ok(())
    }

    /// The line in the bell, one tap away from Disconnect. "Allowed", not "connected": the agent has not collected yet. The bell translates
    /// these texts by their exact wording.
    async fn notify(&self, profile_id: Uuid) -> Result<(), DbError> {
        sqlx::query(
            r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, url, "actorName", read, "createdAt")
               VALUES ($1, $2, 'system', $3, $4, '/dashboard/dev', $5, false, $6)"#,
        )
        .bind(cuid())
        .bind(profile_id)
        .bind("An AI agent was allowed to connect to your shop")
        .bind("If this was not you, disconnect it now in Dashboard › Developers.")
        .bind(Edition::Marketplace.site_name())
        .bind(DbTime::now())
        .execute(self.grants.db.one_write())
        .await?;
        Ok(())
    }

    async fn collect(
        &self,
        claim_token: &str,
        now: i64,
    ) -> Result<Result<Collected, Refusal>, DbError> {
        let Some((reg_id, _)) = self.registration(claim_token, now).await? else {
            return Ok(refused(
                "expired_token",
                "The claim ceremony window has closed.",
            ));
        };
        // A second less than we ask for, because networks are uneven.
        let pause = lifetime(POLL_INTERVAL_SECONDS - 1);
        let key = self.key("poll", &reg_id);
        if !self.kv().set_if_absent(&key, &1, pause).await? {
            let message = format!("Poll at most every {POLL_INTERVAL_SECONDS} seconds.");
            return Ok(refused("slow_down", &message));
        }
        let key_id = match self.answer(&reg_id).await? {
            None => {
                return Ok(refused(
                    "authorization_pending",
                    "The user has not yet completed the ceremony.",
                ));
            }
            Some(Answer {
                allow: true,
                key_id,
            }) => key_id.unwrap_or_default(),
            Some(_) => {
                return Ok(refused(
                    "access_denied",
                    "The person refused the connection.",
                ));
            }
        };
        let Some(row) = self.agent_row(&key_id).await? else {
            return Ok(invalid_grant("The connection no longer exists."));
        };
        // Again, because the person may have lost the shop since.
        if !self.still_has_shop(&row).await? {
            return Ok(invalid_grant("This shop can no longer be connected."));
        }
        let identity_assertion = format!("{ASSERTION_PREFIX}{key_id}_{}", secret());
        let live = sqlx::query(
            r#"UPDATE "ApiKey" SET "revokedAt" = NULL, "lastUsedAt" = $2, "hashedKey" = $3, name = $4
                WHERE id = $1 AND "revokedAt" = $5 AND "lastUsedAt" IS NULL"#,
        )
        .bind(&key_id)
        .bind(at(now))
        .bind(hash_of_assertion(&identity_assertion))
        .bind(format!("AI agent (connected {:.10})", at(now).to_string()))
        .bind(pending_at())
        .execute(self.grants.db.one_write())
        .await?;
        if live.rows_affected() != 1 {
            // Collected before: somebody else may hold the claim token, so what it gave ends too (OAuth 2.1, 4.1.3).
            end_grant(&self.grants.db, &key_id, at(now)).await?;
            return Ok(invalid_grant("This claim was already exchanged."));
        }
        Ok(Ok(Collected {
            assertion_expires: row.created_at.millis().div_euclid(1000) + GRANT_MAX_AGE_SECONDS,
            grant: row.tokens(key_id),
            identity_assertion,
        }))
    }

    /// The grant with this id, if it is one of this ceremony.
    async fn agent_row(&self, id: &str) -> Result<Option<Row>, DbError> {
        let row: Option<Row> = sqlx::query_as(
            r#"SELECT "sellerId", "profileId", scopes, prefix, "hashedKey", "revokedAt", "createdAt" FROM "ApiKey" WHERE id = $1"#,
        )
        .bind(id)
        .fetch_optional(&self.grants.db)
        .await?;
        let ours = self.grants.oauth.agent_grant_prefix();
        Ok(row.filter(|row| row.prefix.starts_with(&ours)))
    }

    async fn still_has_shop(&self, row: &Row) -> Result<bool, DbError> {
        let shop = self.grants.eligible_shop(row.profile_id).await?;
        Ok(shop.is_ok_and(|shop| Some(shop.id) == row.seller_id))
    }

    async fn exchange(
        &self,
        assertion: &str,
        scope: &str,
        now: i64,
    ) -> Result<Result<AgentTokens, Refusal>, DbError> {
        let Some(id) = asserted_row(assertion) else {
            return Ok(invalid_grant(
                "assertion must be an identity_assertion this server issued; assertions from agent providers (ID-JAG) are not accepted.",
            ));
        };
        let row = self.agent_row(id).await?.filter(|row| {
            row.revoked_at.is_none() && same(&row.hashed_key, &hash_of_assertion(assertion))
        });
        let Some(row) = row else {
            return Ok(invalid_grant(
                "The identity_assertion is invalid or its connection was ended.",
            ));
        };
        let expired = row.created_at.millis() + GRANT_MAX_AGE_SECONDS * 1000 < now * 1000;
        if !self.still_has_shop(&row).await? || expired {
            end_grant(&self.grants.db, id, at(now)).await?;
            return Ok(invalid_grant(if expired {
                "This connection has expired; register again."
            } else {
                "This shop can no longer be connected; register again."
            }));
        }
        let mut grant = row.tokens(id.to_owned());
        let asked: Vec<String> = words(scope).map(str::to_owned).collect();
        if asked.iter().any(|scope| !grant.scopes.contains(scope)) {
            return Ok(refused(
                "invalid_scope",
                "An exchange can only keep or narrow the scopes granted.",
            ));
        }
        if !asked.is_empty() {
            grant.scopes = asked;
        }
        touch(&self.grants.db, id, at(now), "agent-auth.touch");
        Ok(Ok(grant))
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    seller_id: Option<String>,
    profile_id: Uuid,
    scopes: String,
    prefix: String,
    hashed_key: String,
    revoked_at: Option<DbTime>,
    created_at: DbTime,
}

impl Row {
    fn tokens(self, key_id: String) -> AgentTokens {
        AgentTokens {
            key_id,
            seller_id: self.seller_id.unwrap_or_default(),
            profile_id: self.profile_id.to_string(),
            scopes: words(&self.scopes).map(str::to_owned).collect(),
        }
    }
}

// ── For the routes under `/api/agent/identity` ──

/// The registration as the agent reads it, `None` when no code could be made. The same whether or not the email has an account.
pub async fn register_service_auth(cx: &Cx, email: &str, now: f64) -> Result<Option<Value>, Error> {
    Ok(Ceremony::new(cx)?.register(email, now as i64).await?)
}

/// A fresh code for a registration nobody has answered; the one before stops working. `{ ok: true, body }`, or `{ ok: false, status, error,
/// message }`.
pub async fn reissue_attempt(
    cx: &Cx,
    claim_token: &Value,
    email: &Value,
    now: f64,
) -> Result<Value, Error> {
    let claim_token = claim_token.as_str().unwrap_or_default();
    let ceremony = Ceremony::new(cx)?;
    Ok(ceremony.reissue(claim_token, email, now as i64).await?)
}

/// What a code leads to, `{ regId, n, requestedAt }`, if it was made for this person's own email and still works.
pub async fn lookup_by_code(
    cx: &Cx,
    person_email_hash: &str,
    code: &Value,
    now: f64,
) -> Result<Option<Value>, Error> {
    let code = code.as_str().unwrap_or_default();
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(None);
    }
    let ceremony = Ceremony::new(cx)?;
    let key = ceremony.code_key(person_email_hash, &hash_of_code(code));
    let Some(CodeIndex { reg_id, n }) = ceremony.kv().get(&key).await? else {
        return Ok(None);
    };
    #[allow(clippy::cast_precision_loss)] // at most a few
    open_attempt(cx, &reg_id, n as f64, person_email_hash, now).await
}

/// `{ regId, n, requestedAt }` while attempt `n` is the newest of its registration, for this email, unanswered and not too old.
pub async fn open_attempt(
    cx: &Cx,
    reg_id: &str,
    n: f64,
    person_email_hash: &str,
    now: f64,
) -> Result<Option<Value>, Error> {
    let ceremony = Ceremony::new(cx)?;
    let open = ceremony
        .open(reg_id, n, person_email_hash, now as i64)
        .await?;
    Ok(open.map(serde_json::to_value).transpose()?)
}

/// Allow: a pending grant for the person's shop, which the agent's next poll turns live, and a line in the person's bell. `false` when the
/// registration was answered meanwhile. `a` is what [`open_attempt`] gave.
pub async fn complete_claim(
    cx: &Cx,
    a: &Value,
    profile_id: &str,
    seller_id: &str,
    now: f64,
) -> Result<bool, Error> {
    let ceremony = Ceremony::new(cx)?;
    let OpenAttempt { reg_id, .. } = OpenAttempt::deserialize(a)?;
    let profile_id = Uuid::parse_str(profile_id)
        .map_err(|_| Error::Other("the id of a profile is no UUID".into()))?;
    let seller_id = seller_id.to_owned();
    let allow = async move {
        ceremony
            .allow(&reg_id, profile_id, &seller_id, now as i64)
            .await
    };
    Ok(cx.db.run_to_end(allow).await?)
}

/// `allowed` or `denied`, so that a second press of the same button shows what the first one did.
pub async fn answer_of(cx: &Cx, reg_id: &str) -> Result<Option<String>, Error> {
    let answer = Ceremony::new(cx)?.answer(reg_id).await?;
    let word = |answer: Answer| if answer.allow { "allowed" } else { "denied" };
    Ok(answer.map(word).map(str::to_owned))
}

/// Cancel. `false` when the registration was answered before.
pub async fn deny_claim(cx: &Cx, a: &Value) -> Result<bool, Error> {
    let OpenAttempt { reg_id, .. } = OpenAttempt::deserialize(a)?;
    let answer = Answer {
        allow: false,
        key_id: None,
    };
    Ok(Ceremony::new(cx)?.give_answer(&reg_id, &answer).await?)
}

// ── For the token endpoint ──

/// The grant [`CLAIM_GRANT`]: gives the credentials once. Whoever comes again with the same claim token ends the connection.
pub async fn poll_claim(
    cx: &Cx,
    claim_token: &str,
    now: i64,
) -> Result<Result<Collected, Refusal>, Error> {
    let (ceremony, claim_token) = (Ceremony::new(cx)?, claim_token.to_owned());
    let collect = async move { ceremony.collect(&claim_token, now).await };
    Ok(cx.db.run_to_end(collect).await?)
}

/// The grant [`JWT_BEARER_GRANT`], for an assertion of ours: checked against its row every time. An empty `scope`, which is also what one that is no
/// text counts as, is all of them.
pub async fn exchange_assertion(
    cx: &Cx,
    assertion: &str,
    scope: &str,
    now: i64,
) -> Result<Result<AgentTokens, Refusal>, Error> {
    let ceremony = Ceremony::new(cx)?;
    let (assertion, scope) = (assertion.to_owned(), scope.to_owned());
    let exchange = async move { ceremony.exchange(&assertion, &scope, now).await };
    Ok(cx.db.run_to_end(exchange).await?)
}

#[cfg(test)]
#[path = "agent_auth_tests.rs"]
mod tests;
