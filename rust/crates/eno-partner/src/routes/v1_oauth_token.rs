//! `src/app/api/v1/oauth/token/route.ts`; unit `area:v1#2`, note `area-v1-2.md`.
//!
//! The token endpoint (OAuth 2.0). A shop's program trades its API key for an access token of an hour, so that the key is not on the wire
//! with every call; an app or an agent, for which a person signed in, trades a code, a refresh token or what it was given at its
//! registration. The errors are those of RFC 6749, 5.2, not the envelope of the rest of `/api/v1`.
#![warn(unused, clippy::all, clippy::todo)]

use std::{borrow::Cow, time::Duration};

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, RateLimit, Window, sqlx};
use eno_guard::{BodyFault, ClientIp, JSON_BODY_CAP, Json, Secret, exports, read_bytes};
use eno_oauth::{
    agent_auth::{AgentTokens, CLAIM_GRANT, JWT_BEARER_GRANT, exchange_assertion, poll_claim},
    auth::{hash_api_key, is_api_key},
    oauth::{
        AccessClaims, OAuth, TOKEN_RATE_PER_CLIENT, TOKEN_RATE_PER_IP, TOKEN_RATE_WINDOW_SEC,
        TOKEN_TTL_SECONDS,
    },
    oauth_grant::{GRANT_PREFIX, Grants, Redeem, Refusal, Rotate},
    respond::{PartnerApi, rate_limit_headers, tightest},
};
use js_compat::{
    base64::decode_lenient,
    json::parse_bytes,
    text::{is_space, trim, trim_start, utf16_truncate},
    url::decode_component,
    value::{to_text, truthy},
};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::oauth_authorize::Form;

/// Of one address in a minute. Agents ask every five seconds, and many of them share the few addresses of their host. What they show is 32
/// random bytes, so this bounds the load and guards against no guessing.
const AGENT_POLLS_PER_IP: i32 = 300;
const AGENT_EXCHANGES_PER_IP: i32 = 120;
const MINUTE: Window = Window::minutes(1);

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/v1/oauth/token", exports().post(post).done())
}

async fn post(
    State(cx): State<Cx>,
    PartnerApi { grants, .. }: PartnerApi,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let bytes = match read_bytes(request, JSON_BODY_CAP).await {
        Ok(bytes) => bytes,
        Err(BodyFault::TooLarge) => {
            let status = StatusCode::PAYLOAD_TOO_LARGE;
            return Stop::new(status, "invalid_request", "Request body too large.").into_response();
        }
        // What is missing is refused below.
        Err(_) => Default::default(),
    };
    let ask = Ask {
        cx: &cx,
        grants: &grants,
        ip: &ip,
        body: Fields::read(&headers, &bytes),
    };
    let kind = ask.body.text("grant_type");
    let answer = match &*kind {
        CLAIM_GRANT => ask.claim().await,
        JWT_BEARER_GRANT => ask.assertion().await,
        "authorization_code" | "refresh_token" => ask.sign_in(&kind).await,
        "client_credentials" => ask.client_credentials(&headers).await,
        _ => Err(Stop::new(
            StatusCode::BAD_REQUEST,
            "unsupported_grant_type",
            format!(
                "grant_type must be client_credentials, authorization_code, refresh_token, {CLAIM_GRANT} or {JWT_BEARER_GRANT}."
            ),
        )),
    };
    answer.unwrap_or_else(IntoResponse::into_response)
}

// ── What is answered ──

/// A refusal. `rate` only where a limiter counted, and not everywhere there: who guesses keys is not told how fast they may.
struct Stop {
    status: StatusCode,
    error: &'static str,
    description: Cow<'static, str>,
    rate: Option<RateLimit>,
}

impl Stop {
    fn new(
        status: StatusCode,
        error: &'static str,
        description: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            status,
            error,
            description: description.into(),
            rate: None,
        }
    }

    fn unavailable(description: &'static str) -> Self {
        let status = StatusCode::SERVICE_UNAVAILABLE;
        Self::new(status, "temporarily_unavailable", description)
    }

    /// Without a key nothing can be signed.
    fn unsigned() -> Self {
        Self::unavailable("Token signing is temporarily unavailable.")
    }

    fn invalid_client(description: &'static str) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "invalid_client", description)
    }

    fn with(self, rate: RateLimit) -> Self {
        Self {
            rate: Some(rate),
            ..self
        }
    }
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Self {
        Self::new(StatusCode::BAD_REQUEST, refusal.error, refusal.description)
    }
}

impl IntoResponse for Stop {
    fn into_response(self) -> Response {
        let body = json!({ "error": self.error, "error_description": self.description });
        let mut answer = finished(self.status, body, self.rate.as_ref());
        if let (StatusCode::TOO_MANY_REQUESTS, Some(rate)) = (self.status, &self.rate) {
            let seconds = HeaderValue::from(rate.reset_sec);
            answer.headers_mut().insert(header::RETRY_AFTER, seconds);
        }
        answer
    }
}

/// ⛔ `no-store` on every answer (RFC 6749, 5.1).
fn finished(status: StatusCode, body: Value, rate: Option<&RateLimit>) -> Response {
    let headers = [
        (header::CACHE_CONTROL, "no-store"),
        (header::PRAGMA, "no-cache"),
    ];
    let mut answer = (status, headers, Json(body)).into_response();
    let rate = rate.into_iter().flat_map(rate_limit_headers);
    answer.headers_mut().extend(rate);
    answer
}

fn token(oauth: &OAuth, claims: &AccessClaims, now: i64) -> Result<Value, Stop> {
    let token = oauth.issue_access_token(claims, now);
    let token = token.ok_or_else(Stop::unsigned)?;
    Ok(json!({
        "access_token": token,
        "token_type": "Bearer",
        "expires_in": TOKEN_TTL_SECONDS,
        "scope": claims.scopes.join(" "),
    }))
}

fn within(rate: RateLimit) -> Result<RateLimit, Stop> {
    if rate.success {
        return Ok(rate);
    }
    let description = "Too many token requests. Slow down.";
    let status = StatusCode::TOO_MANY_REQUESTS;
    Err(Stop::new(status, "invalid_request", description).with(rate))
}

/// In whole seconds.
fn now() -> i64 {
    DbTime::now().millis().div_euclid(1000)
}

// ── What is asked ──

/// The body: a form, as the standard has it, or JSON. One that cannot be read has no fields.
struct Fields(Value);

impl Fields {
    fn read(headers: &HeaderMap, bytes: &[u8]) -> Self {
        let kind = headers.get(header::CONTENT_TYPE);
        let kind = kind.map_or(&[][..], HeaderValue::as_bytes);
        let json = String::from_utf8_lossy(kind).contains("application/json");
        Self(if json {
            parse_bytes(bytes).unwrap_or_default()
        } else {
            let mut fields = Map::new();
            for (name, value) in Form::read(kind, bytes).map_or_else(Vec::new, Form::fields) {
                // Of a name that comes twice the last one counts. A file as Bun writes it.
                let value = value.unwrap_or_else(|| "[object Blob]".to_owned());
                fields.insert(name, value.into());
            }
            fields.into()
        })
    }

    /// `String(body.name || '')`
    fn text(&self, name: &str) -> String {
        self.some_text(name).unwrap_or_default()
    }

    fn some_text(&self, name: &str) -> Option<String> {
        let value = self.0.get(name);
        truthy(value).then(|| to_text(value))
    }

    /// The field if it is a text.
    fn word(&self, name: &str) -> &str {
        self.0.get(name).and_then(Value::as_str).unwrap_or_default()
    }
}

struct Ask<'a> {
    cx: &'a Cx,
    grants: &'a Grants,
    ip: &'a str,
    body: Fields,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Key {
    id: String,
    seller_id: Option<String>,
    profile_id: Uuid,
    scopes: String,
    prefix: String,
    revoked_at: Option<DbTime>,
}

impl Ask<'_> {
    /// The API key of a shop. Whoever has it can already do all of this: the token only keeps it off the wire.
    async fn client_credentials(&self, headers: &HeaderMap) -> Result<Response, Stop> {
        let (id, secret) = self.credentials(headers).unwrap_or_default();
        if !is_api_key(&secret) {
            return Err(Stop::invalid_client(
                "client_secret must be a valid eno API key.",
            ));
        }
        let db = &self.grants.db;
        // By address, because a guesser can change the key with every call; and by client, for one that many addresses try.
        let client = if id.is_empty() {
            utf16_truncate(&secret, 16)
        } else {
            id.clone()
        };
        let (by_ip, by_client) = tokio::join!(
            db.rate_limit(
                "oauth-token",
                self.ip,
                per_minute(TOKEN_RATE_PER_IP),
                MINUTE
            ),
            db.rate_limit(
                "oauth-token-client",
                &client,
                per_minute(TOKEN_RATE_PER_CLIENT),
                MINUTE
            ),
        );
        let both = by_ip.success && by_client.success;
        let rate = within(RateLimit {
            success: both,
            ..tightest(by_ip, by_client)
        })?;

        let key = key(db, &secret).await.map_err(|error| {
            tracing::error!(%error, op = "oauth.client_credentials", "a key could not be read");
            Stop::unavailable("Authentication is temporarily unavailable.")
        })?;
        let refused = || Stop::invalid_client("Invalid or revoked client credentials.");
        let key = key.filter(|key| key.revoked_at.is_none());
        // ⛔ Never the row of a sign-in: whatever becomes of the hashes, a refresh token must not turn into a key.
        let key = key.filter(|key| !key.prefix.starts_with(GRANT_PREFIX));
        let key = key.ok_or_else(refused)?;
        let shop = key.seller_id.filter(|shop| !shop.is_empty());
        let shop = shop.ok_or_else(refused)?;
        let its_id = Secret::new(&key.prefix).is_some_and(|prefix| prefix.is(id.as_bytes()));
        if !id.is_empty() && !its_id {
            return Err(Stop::invalid_client(
                "client_id does not match client_secret.",
            ));
        }
        let has = words(&key.scopes);
        let asked = words(&self.body.text("scope"));
        if let Some(scope) = asked.iter().find(|scope| !has.contains(scope)) {
            let description = format!("The key does not have the \"{scope}\" scope.");
            let status = StatusCode::BAD_REQUEST;
            return Err(Stop::new(status, "invalid_scope", description));
        }
        let claims = AccessClaims {
            key_id: key.id,
            seller_id: shop,
            profile_id: key.profile_id.to_string(),
            scopes: if asked.is_empty() { has } else { asked },
            aud: None,
        };
        let body = token(&self.grants.oauth, &claims, now())?;
        touch(db, claims.key_id);
        Ok(finished(StatusCode::OK, body, Some(&rate)))
    }

    /// `client_id` and `client_secret`, from HTTP Basic before the body. None for a bad escape.
    fn credentials(&self, headers: &HeaderMap) -> Option<(String, String)> {
        let given = headers.get(header::AUTHORIZATION);
        let given = given.map_or(&[][..], HeaderValue::as_bytes);
        let given: String = given.iter().copied().map(char::from).collect();
        let basic = trim(&given).split_at_checked(5).and_then(|(kind, rest)| {
            (kind.eq_ignore_ascii_case("basic") && rest.starts_with(is_space)).then_some(rest)
        });
        if let Some(basic) = basic {
            let pair = decode_lenient(trim_start(basic));
            if let Some((id, secret)) = String::from_utf8_lossy(&pair).split_once(':') {
                return Some((decode_component(id)?, decode_component(secret)?));
            }
        }
        Some((self.body.text("client_id"), self.body.text("client_secret")))
    }

    /// An app for which a person signed in. It is public and proves itself by PKCE and by what it holds, not by a secret.
    async fn sign_in(&self, kind: &str) -> Result<Response, Stop> {
        let client_id = self.body.text("client_id");
        if client_id.is_empty() {
            let status = StatusCode::BAD_REQUEST;
            let description = "client_id is required.";
            return Err(Stop::new(status, "invalid_request", description));
        }
        // Not by client: its id is public, so a stranger could use up the budget of all its people.
        let rate = self
            .count("oauth-token", per_minute(TOKEN_RATE_PER_IP))
            .await?;
        let (body, now) = (&self.body, now());
        let resource = body.some_text("resource");
        let grant = if kind == "authorization_code" {
            let ask = Redeem {
                code: body.text("code"),
                verifier: body.text("code_verifier"),
                redirect_uri: body.text("redirect_uri"),
                client_id,
                resource,
            };
            self.grants.redeem_code(ask, now).await
        } else {
            let ask = Rotate {
                refresh_token: body.text("refresh_token"),
                client_id,
                scope: body.some_text("scope"),
                resource,
            };
            self.grants.rotate_refresh(ask, now).await
        };
        let grant = grant.map_err(|error| {
            tracing::error!(%error, op = format!("oauth.{kind}"), "an app got no token");
            Stop::unavailable("The sign-in service is temporarily unavailable.").with(rate)
        })?;
        let grant = grant.map_err(|refusal| Stop::from(refusal).with(rate))?;
        let claims = self.for_mcp(
            grant.key_id,
            grant.seller_id,
            grant.profile_id,
            grant.scopes,
        );
        let token = token(&self.grants.oauth, &claims, now);
        let mut body = token.map_err(|stop| stop.with(rate))?;
        body["refresh_token"] = grant.refresh_token.into();
        Ok(finished(StatusCode::OK, body, Some(&rate)))
    }

    /// An agent that registered with its person's email: until the person has said yes it is told to wait, then it is answered once.
    async fn claim(&self) -> Result<Response, Stop> {
        let rate = self.count("oauth-agent-poll", AGENT_POLLS_PER_IP).await?;
        let now = now();
        let polled = poll_claim(self.cx, self.body.word("claim_token"), now).await;
        let polled = polled.map_err(|error| agents_away("oauth.agent.claim", &error, rate))?;
        let got = polled.map_err(|refusal| Stop::from(refusal).with(rate))?;
        let mut body = self.agent_token(got.grant, now, rate)?;
        body["identity_assertion"] = got.identity_assertion.into();
        body["assertion_expires"] = json!(DbTime::from_millis(
            got.assertion_expires.saturating_mul(1000)
        ));
        Ok(finished(StatusCode::OK, body, Some(&rate)))
    }

    /// The same agent, later: a fresh access token for its assertion.
    async fn assertion(&self) -> Result<Response, Stop> {
        let rate = self
            .count("oauth-agent-exchange", AGENT_EXCHANGES_PER_IP)
            .await?;
        let (body, now) = (&self.body, now());
        let (assertion, scope) = (body.word("assertion"), body.word("scope"));
        let exchanged = exchange_assertion(self.cx, assertion, scope, now).await;
        let grant = exchanged.map_err(|error| agents_away("oauth.agent.exchange", &error, rate))?;
        let grant = grant.map_err(|refusal| Stop::from(refusal).with(rate))?;
        let body = self.agent_token(grant, now, rate)?;
        Ok(finished(StatusCode::OK, body, Some(&rate)))
    }

    fn agent_token(&self, grant: AgentTokens, now: i64, rate: RateLimit) -> Result<Value, Stop> {
        let claims = self.for_mcp(
            grant.key_id,
            grant.seller_id,
            grant.profile_id,
            grant.scopes,
        );
        token(&self.grants.oauth, &claims, now).map_err(|stop| stop.with(rate))
    }

    /// Counts by address. ⛔ Then the signing key, before a code, a refresh token or a claim is spent for an answer that cannot be given.
    async fn count(&self, bucket: &str, most: i32) -> Result<RateLimit, Stop> {
        let rate = self.grants.db.rate_limit(bucket, self.ip, most, MINUTE);
        let rate = within(rate.await)?;
        if self.grants.oauth.can_sign() {
            Ok(rate)
        } else {
            Err(Stop::unsigned().with(rate))
        }
    }

    /// The token of a sign-in is good at the MCP server and nowhere else.
    fn for_mcp(
        &self,
        key_id: String,
        seller_id: String,
        profile_id: String,
        scopes: Vec<String>,
    ) -> AccessClaims {
        AccessClaims {
            key_id,
            seller_id,
            profile_id,
            scopes,
            aud: Some(self.grants.oauth.mcp_resource().to_owned()),
        }
    }
}

fn agents_away(op: &'static str, error: &eno_core::cx::Error, rate: RateLimit) -> Stop {
    tracing::error!(%error, op, "an agent got no token");
    Stop::unavailable("The agent sign-in service is temporarily unavailable.").with(rate)
}

/// The limits of `eno_oauth::oauth` are far inside.
fn per_minute(limit: i64) -> i32 {
    debug_assert_eq!(TOKEN_RATE_WINDOW_SEC, 60);
    i32::try_from(limit).unwrap_or(i32::MAX)
}

/// `text.split(/\s+/).filter(Boolean)`
fn words(text: &str) -> Vec<String> {
    let words = text.split(is_space).filter(|word| !word.is_empty());
    words.map(str::to_owned).collect()
}

async fn key(db: &Db, secret: &str) -> Result<Option<Key>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT id, "sellerId", "profileId", scopes, prefix, "revokedAt" FROM "ApiKey" WHERE "hashedKey" = $1"#,
    )
    .bind(hash_api_key(secret))
    .fetch_optional(db)
    .await?)
}

/// Notes the last use. Nobody waits for it, and its failure is only logged.
fn touch(db: &Db, id: String) {
    let (own, used) = (db.clone(), DbTime::now());
    db.spawn_tracked("oauth.touchLastUsed", Duration::from_secs(15), async move {
        let done = sqlx::query(r#"UPDATE "ApiKey" SET "lastUsedAt" = $2 WHERE id = $1"#)
            .bind(id)
            .bind(used)
            .execute(own.one_write());
        if let Err(error) = done.await {
            tracing::error!(%error, op = "oauth.touchLastUsed", "the last use of a key was not noted");
        }
    });
}
