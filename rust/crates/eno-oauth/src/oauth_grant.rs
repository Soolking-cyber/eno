//! `src/lib/api/oauth-grant.ts`: "Sign in with eno" for apps (OAuth 2.1, authorization code with PKCE) for the MCP server. Who may ask, what
//! an Allow makes, and how the grant lives on.
//!
//! A grant is a row of `ApiKey`, so that Revoke in the dashboard ends it. Allow writes it *pending*: `revokedAt` is the epoch, which no real
//! revocation writes. Its code turns it live, by one UPDATE on that state, so a code works once. From then on `hashedKey` holds the hash of
//! the refresh token of the moment, and every refresh is a compare-and-swap on it. A code or a token that comes back ends the grant.
//!
//! Nothing that lives long is signed. A code or a token is spent before its answer arrives; when the answer is lost, the person signs in
//! again. That is on purpose: every way to recover it opened a race.
#![warn(unused, clippy::all)]

use std::{sync::Arc, time::Duration};

use axum::http::HeaderMap;
use eno_core::supabase_server_fetch::{AuthUser, SupabaseHttp};
use eno_db::{BoxFuture, Db, DbError, DbTime, cuid};
use eno_fetch::{Bounds, Call, Fetch, Redirects};
use eno_session::supabase_server::{GetUser, SupabaseServer};
use js_compat::{
    base64::encode_url,
    json,
    text::{to_lower_case, trim, utf16_len, utf16_truncate},
    url::Query,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use url::Url;
use uuid::Uuid;

pub use crate::oauth::OAuth;
use crate::oauth::{
    MESSAGING_SCOPES, SIGN_IN_SCOPES, lives, random, random_uuid, read_claims, same, sign, words,
};

pub const CODE_TTL_SECONDS: i64 = 60;
pub const CONSENT_TTL_SECONDS: i64 = 600;
/// A grant ends this long after it was made, however often it is refreshed.
pub const GRANT_MAX_AGE_SECONDS: i64 = 180 * 24 * 3600;

/// `ApiKey.prefix` of every sign-in grant. Behind it 10 hex digits of [`OAuth::client_binding`] and 12 random ones.
pub const GRANT_PREFIX: &str = "oag_";
/// `ApiKey.prefix` of every grant of an agent registration: a binding that no app can have, because it is the hash of a URN and a client
/// id is an https address. Refresh tokens and the clearing of old pending rows leave these alone.
pub const AGENT_GRANT_FAMILY: &str = "oag_9da3acdf4e";
const REFRESH_PREFIX: &str = "eno_rt_";

/// What a sign-in grants when the app names no scope: never `media:write`, `ads:write` or a chat scope.
pub const DEFAULT_SIGN_IN_SCOPES: [&str; 3] = ["listings:read", "listings:write", "analytics:read"];

const PENDING_NAME: &str = " (sign-in pending)";
/// The largest client document, and the longest wait for it.
const DOCUMENT: Bounds = Bounds::new(Duration::from_secs(5), 5 * 1024);

/// `ApiKey.revokedAt` of a grant nobody has redeemed yet: the epoch.
#[must_use]
pub fn pending_at() -> DbTime {
    DbTime::from(OffsetDateTime::UNIX_EPOCH)
}

/// An error of the OAuth protocol, with its code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub error: &'static str,
    pub description: String,
}

fn refused<T>(error: &'static str, description: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal {
        error,
        description: description.into(),
    })
}

fn invalid_grant<T>(description: &str) -> Result<T, Refusal> {
    refused("invalid_grant", description)
}

fn sha256_hex(text: &str) -> String {
    let hash = Sha256::digest(text.as_bytes());
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The hash of a secret for one purpose: the same secret under another label never matches.
#[must_use]
pub fn labelled_hash(label: &str, secret: &str) -> String {
    sha256_hex(&format!("{label}:{secret}"))
}

fn refresh_hash(token: &str) -> String {
    labelled_hash("eno-rt", token)
}

// ── Clients: an app's id is the https address of a document about it. There is no registration. ──

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientInfo {
    pub client_id: String,
    pub name: String,
    pub host: String,
    pub redirect_uris: Vec<String>,
}

fn has_hash(url: &Url) -> bool {
    url.fragment().is_some_and(|hash| !hash.is_empty())
}

fn has_login(url: &Url) -> bool {
    !url.username().is_empty() || url.password().is_some_and(|word| !word.is_empty())
}

/// An address on the person's own computer, where a desktop app waits.
fn is_loopback(url: &Url) -> bool {
    url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

fn redirect_uri_allowed(raw: &str) -> bool {
    Url::parse(raw).is_ok_and(|url| {
        !has_hash(&url) && !has_login(&url) && (url.scheme() == "https" || is_loopback(&url))
    })
}

/// Whether an app registered this return address: to the letter, but on the person's own computer with any port, because a desktop app
/// takes the one that is free (RFC 8252, 7.3).
#[must_use]
pub fn redirect_matches(registered: &[String], sent: &str) -> bool {
    if registered.iter().any(|address| address == sent) {
        return true;
    }
    let Ok(sent) = Url::parse(sent) else {
        return false;
    };
    let search = |url: &Url| url.query().unwrap_or_default().to_owned();
    is_loopback(&sent)
        && !has_hash(&sent)
        && registered
            .iter()
            .filter_map(|address| Url::parse(address).ok())
            .any(|url| {
                is_loopback(&url)
                    && url.host_str() == sent.host_str()
                    && url.path() == sent.path()
                    && search(&url) == search(&sent)
            })
}

fn client_id_shape_ok(raw: &str) -> bool {
    utf16_len(raw) <= 512
        && Url::parse(raw).is_ok_and(|url| {
            url.scheme() == "https"
                && !has_hash(&url)
                && !has_login(&url)
                && url.path() != "/"
                && !url.path().split('/').any(|part| matches!(part, "." | ".."))
                && url.as_str() == raw
        })
}

/// The app's document as it came, `None` for any answer but a good one.
async fn client_document(fetch: &Fetch, address: &str) -> Option<Vec<u8>> {
    let call = Call::get(address)
        .agent("undici")
        .header("accept", "application/json")
        .header("accept-language", "*")
        .header("sec-fetch-mode", "cors")
        .redirects(Redirects::HandBack);
    let reply = fetch.send(call, DOCUMENT).await.ok()?;
    if !reply.ok() {
        return None;
    }
    reply.bytes().await.ok()
}

fn read_client_document(client_id: &str, body: &[u8]) -> Option<ClientInfo> {
    let doc = json::parse(&String::from_utf8_lossy(body)).ok()?;
    if doc.get("client_id")?.as_str()? != client_id {
        return None;
    }
    // Only an app that can sign in without a secret: nothing but PKCE is checked here. ChatGPT prefers a key and lists "none" beside it.
    let public = |method: &Value| method == "none";
    let listed = || {
        let methods = doc.get("token_endpoint_auth_methods_supported");
        let methods = methods.and_then(Value::as_array);
        methods.is_some_and(|methods| methods.iter().any(public))
    };
    if !doc.get("token_endpoint_auth_method").is_none_or(public) && !listed() {
        return None;
    }
    let addresses = doc.get("redirect_uris")?.as_array()?.iter();
    let redirect_uris: Vec<String> = addresses
        .filter_map(Value::as_str)
        .filter(|address| redirect_uri_allowed(address))
        .map(str::to_owned)
        .collect();
    if redirect_uris.is_empty() {
        return None;
    }
    let url = Url::parse(client_id).ok()?;
    let host = match (url.host_str()?, url.port()) {
        (host, Some(port)) => format!("{host}:{port}"),
        (host, None) => host.to_owned(),
    };
    let name = doc.get("client_name").and_then(Value::as_str);
    let name = name.unwrap_or_default().replace(is_invisible, "");
    let name = Some(trim(&name)).filter(|name| !name.is_empty());
    Some(ClientInfo {
        client_id: client_id.to_owned(),
        name: utf16_truncate(name.unwrap_or(&host), 60),
        host,
        redirect_uris,
    })
}

/// Control characters, and those that hide or turn text: a name must look like what it is.
fn is_invisible(c: char) -> bool {
    matches!(c, '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

// ── What is sealed: the consent screen, the code and the agent's confirmation ──

/// What an app asked for, checked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthRequest {
    pub client_id: String,
    pub redirect_uri: String,
    pub state: String,
    pub code_challenge: String,
    pub scopes: Vec<String>,
    pub resource: String,
}

/// What the consent screen showed, and to whom.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Consent {
    #[serde(flatten)]
    pub request: AuthRequest,
    #[serde(rename = "pid")]
    pub profile_id: Uuid,
    /// The shops the screen offered.
    pub sellers: Vec<String>,
    exp: f64,
    pub nonce: String,
}

/// The agent registration a person looked up, bound to that person and their shop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentTicket {
    pub reg: String,
    /// Which attempt of the registration.
    pub n: i64,
    #[serde(rename = "pid")]
    pub profile_id: Uuid,
    #[serde(rename = "sid")]
    pub seller_id: String,
    iss: String,
    exp: f64,
    pub nonce: String,
}

#[derive(Serialize, Deserialize)]
struct Code {
    kid: String,
    cid: String,
    ruri: String,
    chal: String,
    scope: String,
    res: String,
    exp: i64,
}

#[derive(Serialize)]
struct Sealed<'a, T> {
    #[serde(flatten)]
    claims: &'a T,
    typ: &'a str,
}

#[allow(clippy::cast_precision_loss)] // a time in seconds is far below 2^53
fn expiry(now: i64, ttl: i64) -> f64 {
    (now + ttl) as f64
}

impl OAuth {
    #[must_use]
    pub fn mcp_chatgpt_resource(&self) -> String {
        format!("{}/chatgpt", self.mcp_resource())
    }

    #[must_use]
    pub fn mcp_ads_resource(&self) -> String {
        format!("{}/ads", self.mcp_resource())
    }

    #[must_use]
    pub fn mcp_pilot_resource(&self) -> String {
        format!("{}/pilot", self.mcp_resource())
    }

    /// The MCP server under one of its four addresses, with or without a slash at the end. A grant is for all of them.
    #[must_use]
    pub fn is_mcp_resource(&self, address: &str) -> bool {
        let address = address.strip_suffix('/').unwrap_or(address);
        let rest = address.strip_prefix(self.mcp_resource());
        matches!(rest, Some("" | "/chatgpt" | "/ads" | "/pilot"))
    }

    /// Ties a grant to its app, and to this site: another one on the same database cannot refresh it.
    #[must_use]
    pub fn client_binding(&self, client_id: &str) -> String {
        let mut hash = sha256_hex(&format!("client:{}:{client_id}", self.issuer()));
        hash.truncate(10);
        hash
    }

    /// The start of `ApiKey.prefix` of this app's grants.
    fn app_prefix(&self, client_id: &str) -> String {
        format!("{GRANT_PREFIX}{}", self.client_binding(client_id))
    }

    /// `ApiKey.prefix` of this site's agent grants, before the random part.
    #[must_use]
    pub fn agent_grant_prefix(&self) -> String {
        let site = sha256_hex(&format!("issuer:{}", self.issuer()));
        format!("{AGENT_GRANT_FAMILY}{:.4}", site)
    }

    fn seal(&self, typ: &str, claims: &impl Serialize) -> Option<String> {
        let key = self.grant_key()?;
        let payload = json::stringify(&Sealed { claims, typ }).ok()?;
        let payload = encode_url(payload.as_bytes());
        let signature = sign(key, &format!("{typ}.{payload}"));
        Some(format!("{payload}.{signature}"))
    }

    /// The claims, and whether they still live. `None` for whatever we did not seal as this type.
    fn open<T: DeserializeOwned>(&self, typ: &str, sealed: &str, now: i64) -> Option<(T, bool)> {
        let key = self.grant_key()?;
        let (payload, signature) = sealed.split_once('.')?;
        if !same(&sign(key, &format!("{typ}.{payload}")), signature) {
            return None;
        }
        let claims = read_claims(payload)?;
        if claims.get("typ")? != typ {
            return None;
        }
        let living = lives(&claims, now)?;
        Some((serde_json::from_value(claims).ok()?, living))
    }

    fn open_living<T: DeserializeOwned>(&self, typ: &str, sealed: &str, now: i64) -> Option<T> {
        let (claims, living) = self.open(typ, sealed, now)?;
        living.then_some(claims)
    }

    /// For the form of the consent screen: the request, the person and the shops offered. Good for ten minutes. `None` without a key.
    #[must_use]
    pub fn issue_consent_ticket(
        &self,
        request: AuthRequest,
        profile_id: Uuid,
        sellers: Vec<String>,
        now: i64,
    ) -> Option<String> {
        let consent = Consent {
            request,
            profile_id,
            sellers,
            exp: expiry(now, CONSENT_TTL_SECONDS),
            nonce: random_uuid().to_string(),
        };
        self.seal("consent", &consent)
    }

    #[must_use]
    pub fn open_consent_ticket(&self, ticket: &str, now: i64) -> Option<Consent> {
        self.open_living("consent", ticket, now)
            .filter(|consent: &Consent| consent.request.resource == self.mcp_resource())
    }

    /// For the confirmation of `/oauth/agent`. `None` without a key.
    #[must_use]
    pub fn issue_agent_ticket(
        &self,
        reg: &str,
        n: i64,
        profile_id: Uuid,
        seller_id: &str,
        now: i64,
        ttl: i64,
    ) -> Option<String> {
        let ticket = AgentTicket {
            reg: reg.to_owned(),
            n,
            profile_id,
            seller_id: seller_id.to_owned(),
            iss: self.issuer().to_owned(),
            exp: expiry(now, ttl),
            nonce: random_uuid().to_string(),
        };
        self.seal("agent", &ticket)
    }

    #[must_use]
    pub fn open_agent_ticket(&self, ticket: &str, now: i64) -> Option<AgentTicket> {
        self.open_living("agent", ticket, now)
            .filter(|ticket: &AgentTicket| ticket.iss == self.issuer())
    }
}

/// What "Allow read-only" would grant. `None` where there is nothing to offer: no scope that only reads, or no other.
#[must_use]
pub fn read_only_scopes(listed: &[String]) -> Option<Vec<String>> {
    let read = listed.iter().filter(|scope| scope.ends_with(":read"));
    let read: Vec<String> = read.cloned().collect();
    (!read.is_empty() && read.len() < listed.len()).then_some(read)
}

fn is_base64_url(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// PKCE, S256: 43 to 128 unreserved characters whose hash is the challenge.
fn pkce_ok(verifier: &str, challenge: &str) -> bool {
    let unreserved = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~');
    (43..=128).contains(&verifier.len())
        && verifier.bytes().all(unreserved)
        && same(&encode_url(&Sha256::digest(verifier.as_bytes())), challenge)
}

/// The row a refresh token names: `eno_rt_<id>_<43 characters>`.
fn refresh_token_row(token: &str) -> Option<&str> {
    let (id, secret) = token.strip_prefix(REFRESH_PREFIX)?.split_once('_')?;
    let id_ok = (20..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    (id_ok && secret.len() == 43 && is_base64_url(secret)).then_some(id)
}

fn new_refresh_token(id: &str) -> String {
    format!("{REFRESH_PREFIX}{id}_{}", encode_url(&random::<32>()))
}

// ── The person ──

#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub enum Verified {
    Person(Person),
    Nobody,
    /// Next has to refresh the session first: `Bridge::session`, before the request changes anything.
    Expired,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Person {
    pub profile_id: Uuid,
    /// In lower case, and only if it was confirmed.
    pub email: Option<String>,
}

/// It names a person.
impl std::fmt::Debug for Person {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Person").finish_non_exhaustive()
    }
}

/// Who is signed in, confirmed by the auth server and never read from the cookie: a grant lives long, so a banned or ended session must
/// not make one.
pub trait VerifiedPerson: Send + Sync {
    fn verified_person<'a>(&'a self, headers: &'a HeaderMap) -> BoxFuture<'a, Verified>;
}

impl VerifiedPerson for SupabaseHttp {
    fn verified_person<'a>(&'a self, headers: &'a HeaderMap) -> BoxFuture<'a, Verified> {
        Box::pin(async move {
            let server = SupabaseServer::new(self, headers, DbTime::now().millis());
            match server.get_user(None).await {
                GetUser::User(user) => Verified::Person(person(&user)),
                GetUser::Nobody(_) => Verified::Nobody,
                GetUser::Expired => Verified::Expired,
            }
        })
    }
}

fn person(user: &AuthUser) -> Person {
    let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    let confirmed = filled(&user.email_confirmed_at).and_then(|_| filled(&user.email));
    Person {
        profile_id: user.id,
        email: confirmed.map(|email| to_lower_case(trim(&email))),
    }
}

// ── Grants ──

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shop {
    pub id: String,
    pub name: String,
}

/// Why an account can connect no shop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotEligible {
    NoShop,
    NotBusiness,
    /// Held, suspended, or gone.
    Restricted,
}

/// What a sign-in connects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// `None`: the person alone, for chat.
    pub shop: Option<Shop>,
    pub scopes: Vec<String>,
    /// The app also asked for a shop's scopes, which this person cannot give. The screen says so.
    pub narrowed: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct GrantTokens {
    pub key_id: String,
    /// Empty for a grant of the person alone. No shop has that id, so no tool of a shop accepts it.
    pub seller_id: String,
    pub profile_id: String,
    pub scopes: Vec<String>,
    pub refresh_token: String,
}

/// Its secret must not reach a log.
impl std::fmt::Debug for GrantTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GrantTokens").finish_non_exhaustive()
    }
}

/// The question `authorization_code`. An empty `resource` is none.
pub struct Redeem {
    pub code: String,
    pub verifier: String,
    pub redirect_uri: String,
    pub client_id: String,
    pub resource: Option<String>,
}

/// The question `refresh_token`. An empty `scope` or `resource` is none.
pub struct Rotate {
    pub refresh_token: String,
    pub client_id: String,
    pub scope: Option<String>,
    pub resource: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Revoked {
    Revoked,
    /// Unusable already, or never ours: the server answers 200 and says nothing about it.
    Unknown,
    WrongClient,
}

/// The sign-in grants in the database. What changes a grant runs to its end, also when the visitor leaves.
#[derive(Clone, Debug)]
pub struct Grants {
    pub db: Db,
    /// [`Fetch::public`]: it asks addresses that strangers wrote.
    pub fetch: Fetch,
    pub oauth: Arc<OAuth>,
}

impl Grants {
    /// Who an app is, from its own document: kept for ten minutes, a bad one for one.
    pub async fn load_client(&self, client_id: &str) -> Option<ClientInfo> {
        if !client_id_shape_ok(client_id) {
            return None;
        }
        let key = format!("oauth:cimd:{}", sha256_hex(client_id));
        let kept = self.db.kv().get::<Value>(&key).await;
        let kept = kept.unwrap_or_else(|error| {
            tracing::error!(%error, "oauth-grant.cimdCacheGet");
            None
        });
        if let Some(kept) = kept {
            if kept.get("bad").is_some() {
                return None;
            }
            if let Ok(client) = serde_json::from_value::<ClientInfo>(kept)
                && client.client_id == client_id
            {
                return Some(client);
            }
        }
        let body = client_document(&self.fetch, client_id).await;
        let client = body.and_then(|body| read_client_document(client_id, &body));
        let (value, ttl) = match &client {
            Some(client) => (json!(client), 600),
            None => (json!({ "bad": true }), 60),
        };
        let ttl = Some(Duration::from_secs(ttl));
        if let Err(error) = self.db.kv().set(&key, &value, ttl).await {
            tracing::error!(%error, "oauth-grant.cimdCacheSet");
        }
        client
    }

    /// Checks what an app asks for. A refusal is shown on our own page and never sent to the return address: anybody can register one by
    /// putting a file on the web, and we would lead people wherever a link says.
    pub async fn check_auth_request(
        &self,
        query: &Query,
    ) -> Result<(AuthRequest, ClientInfo), Refusal> {
        let client = self
            .load_client(query.get("client_id").unwrap_or_default())
            .await;
        let Some(client) = client else {
            return refused(
                "invalid_client",
                "The app asking to connect could not be identified.",
            );
        };
        let request = self.oauth.auth_request(query, &client)?;
        Ok((request, client))
    }

    /// The person's own shop, if an app may be connected to it: only a business account can do that, because only there can it be undone.
    pub async fn eligible_shop(
        &self,
        profile_id: Uuid,
    ) -> Result<Result<Shop, NotEligible>, DbError> {
        Ok(match self.shop_to_connect(profile_id).await? {
            Some((account, state, id, name)) if !is_restricted(&state) => {
                if account.as_deref() != Some("business") {
                    Err(NotEligible::NotBusiness)
                } else if let (Some(id), Some(name)) = (id, name) {
                    Ok(Shop { id, name })
                } else {
                    Err(NotEligible::NoShop)
                }
            }
            _ => Err(NotEligible::Restricted),
        })
    }

    async fn shop_to_connect(&self, profile_id: Uuid) -> Result<Option<Candidate>, DbError> {
        let shop = r#"SELECT "accountType", "enforcementState", id, name FROM shop_to_connect($1)"#;
        let shop = sqlx::query_as(shop).bind(profile_id);
        Ok(shop.fetch_optional(&self.db).await?)
    }

    async fn eligible_person(&self, profile_id: Uuid) -> Result<bool, DbError> {
        let person = self.shop_to_connect(profile_id).await?;
        Ok(person.is_some_and(|(_, state, ..)| !is_restricted(&state)))
    }

    /// What a sign-in with these scopes connects. The consent page and the Allow both ask here, so they cannot disagree.
    ///
    /// Chat scopes alone: the person, whatever the account. Any other: the shop, with all of them. Where there is no shop to connect, the
    /// chat scopes are left for the person.
    pub async fn connect_target(
        &self,
        profile_id: Uuid,
        asked: &[String],
    ) -> Result<Result<Target, NotEligible>, DbError> {
        let chat = asked
            .iter()
            .filter(|scope| MESSAGING_SCOPES.contains(&scope.as_str()));
        let chat: Vec<String> = chat.cloned().collect();
        let person = |narrowed| Target {
            shop: None,
            scopes: chat.clone(),
            narrowed,
        };
        if chat.len() == asked.len() {
            let allowed = self.eligible_person(profile_id).await?;
            return Ok(allowed
                .then(|| person(false))
                .ok_or(NotEligible::Restricted));
        }
        Ok(match self.eligible_shop(profile_id).await? {
            Ok(shop) => Ok(Target {
                shop: Some(shop),
                scopes: asked.to_vec(),
                narrowed: false,
            }),
            // Not restricted, so the person may.
            Err(NotEligible::NoShop | NotEligible::NotBusiness) if !chat.is_empty() => {
                Ok(person(true))
            }
            Err(reason) => Err(reason),
        })
    }

    /// Whether a grant may still act, asked when it is redeemed, at every refresh and on every call: a shop's while the person still has
    /// that very shop, a person's (`None`) while the account may connect at all.
    pub async fn grant_eligible(
        &self,
        profile_id: Uuid,
        seller_id: Option<&str>,
    ) -> Result<bool, DbError> {
        let Some(seller_id) = seller_id else {
            return self.eligible_person(profile_id).await;
        };
        let shop = self.eligible_shop(profile_id).await?;
        Ok(shop.is_ok_and(|shop| shop.id == seller_id))
    }

    /// Whether the app holds a living grant of this person, for any shop, that can do more than read. "Allow read-only" would then promise
    /// what is not true.
    pub async fn has_write_grant(
        &self,
        profile_id: Uuid,
        client_id: &str,
    ) -> Result<bool, DbError> {
        let rows: Vec<String> =
            sqlx::query_scalar("SELECT scopes FROM scopes_granted($1, $2) AS scopes")
                .bind(profile_id)
                .bind(self.oauth.app_prefix(client_id))
                .fetch_all(&self.db)
                .await?;
        Ok(rows
            .iter()
            .any(|held| words(held).any(|scope| !scope.ends_with(":read"))))
    }

    /// `false` when this screen was answered before. The store forgets when the database crashes: then the same person could make a second
    /// grant for the same app, as they could by connecting again.
    pub async fn consume_consent(&self, nonce: &str) -> Result<bool, DbError> {
        let ttl = Duration::from_secs(660);
        self.consume(&format!("oauth:consent:{nonce}"), ttl).await
    }

    /// After an Allow that failed on our side, so that pressing it again works.
    pub async fn release_consent(&self, nonce: &str) {
        let done = self.db.kv().delete(&format!("oauth:consent:{nonce}")).await;
        if let Err(error) = done {
            tracing::error!(%error, "oauth-grant.releaseConsent");
        }
    }

    /// As [`Grants::consume_consent`], for the agent's confirmation.
    pub async fn consume_agent_ticket(&self, nonce: &str) -> Result<bool, DbError> {
        let ttl = Duration::from_secs(900);
        self.consume(&format!("oauth:agent-ticket:{nonce}"), ttl)
            .await
    }

    pub async fn release_agent_ticket(&self, nonce: &str) {
        let key = format!("oauth:agent-ticket:{nonce}");
        if let Err(error) = self.db.kv().delete(&key).await {
            tracing::error!(%error, "oauth-grant.releaseAgentTicket");
        }
    }

    async fn consume(&self, key: &str, ttl: Duration) -> Result<bool, DbError> {
        self.db.kv().set_if_absent(key, &"1", Some(ttl)).await
    }

    /// Allow: a pending grant for the shop, or for the person alone, and the code that turns it live within a minute. `None` without a key,
    /// and when the person has just lost the right to connect it.
    pub async fn approve(
        &self,
        consent: Consent,
        seller_id: Option<String>,
        client_name: &str,
        now: i64,
    ) -> Result<Option<String>, DbError> {
        let me = self.clone();
        let name = utf16_truncate(&format!("{client_name}{PENDING_NAME}"), 120);
        let work = async move {
            let id = cuid();
            let AuthRequest {
                client_id,
                redirect_uri,
                code_challenge,
                scopes,
                resource,
                state: _,
            } = consent.request;
            let scopes = scopes.join(" ");
            let prefix = format!("{}{}", me.oauth.app_prefix(&client_id), hex(&random::<6>()));
            let person = consent.profile_id;
            let begun = me.begin(&id, person, seller_id.as_deref(), &name, &prefix, &scopes);
            if !begun.await? {
                return Ok(None);
            }
            let code = Code {
                kid: id,
                cid: client_id,
                ruri: redirect_uri,
                chal: code_challenge,
                scope: scopes,
                res: resource,
                exp: now + CODE_TTL_SECONDS,
            };
            Ok(me.oauth.seal("code", &code))
        };
        self.db.run_to_end(work).await
    }

    /// A grant nobody can use yet. `false`: this person may not connect this shop.
    pub(crate) async fn begin(
        &self,
        id: &str,
        person: Uuid,
        shop: Option<&str>,
        name: &str,
        prefix: &str,
        scopes: &str,
    ) -> Result<bool, DbError> {
        let begun = sqlx::query_scalar("SELECT grant_begin($1, $2, $3, $4, $5, $6)")
            .bind(id)
            .bind(person)
            .bind(shop)
            .bind(name)
            .bind(prefix)
            .bind(scopes);
        Ok(begun.fetch_one(self.db.one_write()).await?)
    }

    /// The step from pending to living, for an app or, with the prefix of an agent's grants as `family`, for an agent.
    pub(crate) async fn first_use(
        &self,
        id: &str,
        fresh: &str,
        family: &str,
    ) -> Result<Outcome, DbError> {
        let sql = r#"SELECT outcome, "sellerId", "profileId", scopes, "createdAt" FROM grant_redeem($1, $2, $3)"#;
        let redeemed = sqlx::query_as(sql).bind(id).bind(fresh).bind(family);
        Ok(redeemed.fetch_one(self.db.one_write()).await?)
    }

    /// Turns a code into tokens, once. A second time ends the grant.
    pub async fn redeem_code(
        &self,
        ask: Redeem,
        now: i64,
    ) -> Result<Result<GrantTokens, Refusal>, DbError> {
        let me = self.clone();
        self.db
            .run_to_end(async move { me.redeem(ask, now).await })
            .await
    }

    async fn redeem(&self, ask: Redeem, now: i64) -> Result<Result<GrantTokens, Refusal>, DbError> {
        let oauth = &*self.oauth;
        let code = match oauth.open::<Code>("code", &ask.code, now) {
            Some((code, true)) => code,
            old => {
                // Too late, but it may have been redeemed in time: then somebody who holds the code and its verifier shows it again.
                if let Some((old, _)) = old
                    && old.res == oauth.mcp_resource()
                    && old.cid == ask.client_id
                    && pkce_ok(&ask.verifier, &old.chal)
                {
                    sqlx::query("SELECT grant_end($1)")
                        .bind(old.kid)
                        .execute(self.db.one_write())
                        .await?;
                }
                return Ok(invalid_grant("The code is invalid or expired."));
            }
        };
        if code.cid != ask.client_id {
            return Ok(invalid_grant("The code was issued to another client."));
        }
        if code.res != oauth.mcp_resource() {
            return Ok(invalid_grant("The code was issued by another site."));
        }
        if code.ruri != ask.redirect_uri {
            return Ok(invalid_grant(
                "redirect_uri does not match the authorization request.",
            ));
        }
        if !oauth.accepts(ask.resource.as_deref()) {
            return Ok(refused(
                "invalid_target",
                "resource does not match the authorization request.",
            ));
        }
        if !pkce_ok(&ask.verifier, &code.chal) {
            return Ok(invalid_grant(
                "code_verifier does not match the code_challenge.",
            ));
        }
        let refresh_token = new_refresh_token(&code.kid);
        let hash = refresh_hash(&refresh_token);
        let redeemed = self.first_use(&code.kid, &hash, GRANT_PREFIX).await?;
        Ok(match &*redeemed.outcome {
            "ok" => Ok(redeemed.tokens(code.kid, refresh_token)),
            "missing" => invalid_grant("The grant no longer exists."),
            "shop" => invalid_grant("This shop can no longer be connected."),
            "person" => invalid_grant("This account can no longer connect apps."),
            _ => invalid_grant("The code was already used."),
        })
    }

    /// Signs an app out: ends the grant whose refresh token this is, or was before a refresh that crossed the sign-out.
    pub async fn revoke_refresh(&self, token: &str, client_id: &str) -> Result<Revoked, DbError> {
        let Some(id) = refresh_token_row(token) else {
            return Ok(Revoked::Unknown);
        };
        let (db, id, hash) = (self.db.clone(), id.to_owned(), refresh_hash(token));
        let app = self.oauth.app_prefix(client_id);
        let work = async move {
            let ended = sqlx::query_scalar("SELECT grant_sign_out($1, $2, $3)");
            let ended = ended.bind(id).bind(hash).bind(app);
            let ended: String = ended.fetch_one(db.one_write()).await?;
            Ok::<_, DbError>(ended)
        };
        Ok(match &*self.db.run_to_end(work).await? {
            "revoked" => Revoked::Revoked,
            "client" => Revoked::WrongClient,
            _ => Revoked::Unknown,
        })
    }

    /// Turns a refresh token into the next one. An old one that comes back ends the grant, without grace: somebody else may hold its
    /// successor. One that was never issued changes nothing.
    ///
    /// A narrower `scope` is for this answer alone; the grant keeps what the person allowed (RFC 6749, 6).
    pub async fn rotate_refresh(
        &self,
        ask: Rotate,
    ) -> Result<Result<GrantTokens, Refusal>, DbError> {
        let me = self.clone();
        self.db
            .run_to_end(async move { me.rotate(ask).await })
            .await
    }

    async fn rotate(&self, ask: Rotate) -> Result<Result<GrantTokens, Refusal>, DbError> {
        let Some(id) = refresh_token_row(&ask.refresh_token) else {
            return Ok(invalid_grant("The refresh token is invalid."));
        };
        if !self.oauth.accepts(ask.resource.as_deref()) {
            return Ok(self.oauth.other_resource());
        }
        let asked = words(ask.scope.as_deref().unwrap_or_default());
        let asked: Vec<String> = asked.map(str::to_owned).collect();
        let refresh_token = new_refresh_token(id);
        let sql = r#"SELECT outcome, "sellerId", "profileId", scopes, NULL::timestamp AS "createdAt" FROM grant_renew($1, $2, $3, $4, $5)"#;
        let renewed = sqlx::query_as(sql)
            .bind(id)
            .bind(refresh_hash(&ask.refresh_token))
            .bind(refresh_hash(&refresh_token))
            .bind(self.oauth.app_prefix(&ask.client_id))
            .bind(&asked);
        let renewed: Outcome = renewed.fetch_one(self.db.one_write()).await?;
        Ok(match &*renewed.outcome {
            "ok" => Ok(GrantTokens {
                scopes: if asked.is_empty() {
                    renewed.scopes()
                } else {
                    asked
                },
                ..renewed.tokens(id.to_owned(), refresh_token)
            }),
            "revoked" => invalid_grant("The grant was revoked."),
            "client" => invalid_grant("The refresh token was issued to another client."),
            "expired" => invalid_grant("This connection has expired; sign in again."),
            "shop" => invalid_grant("This shop can no longer be connected; sign in again."),
            "person" => invalid_grant("This account can no longer connect apps; sign in again."),
            "scope" => refused(
                "invalid_scope",
                "A refresh can only keep or narrow the scopes granted.",
            ),
            "replayed" => invalid_grant("The refresh token was already used; sign in again."),
            _ => invalid_grant("The refresh token is invalid."),
        })
    }
}

/// The account's type and standing, and the shop, if there is one.
type Candidate = (Option<String>, String, Option<String>, Option<String>);

/// What a step of `scripts/rust-login-grants.sql` answers: how it went, and with `ok` the grant.
#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub(crate) struct Outcome {
    pub(crate) outcome: String,
    pub(crate) seller_id: Option<String>,
    pub(crate) profile_id: Option<Uuid>,
    scopes: Option<String>,
    pub(crate) created_at: Option<DbTime>,
}

impl Outcome {
    pub(crate) fn scopes(&self) -> Vec<String> {
        let scopes = words(self.scopes.as_deref().unwrap_or_default());
        scopes.map(str::to_owned).collect()
    }

    fn tokens(&self, key_id: String, refresh_token: String) -> GrantTokens {
        GrantTokens {
            key_id,
            seller_id: self.seller_id.clone().unwrap_or_default(),
            profile_id: self.profile_id.unwrap_or_default().to_string(),
            scopes: self.scopes(),
            refresh_token,
        }
    }
}

fn is_restricted(state: &str) -> bool {
    matches!(state, "held" | "suspended")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl OAuth {
    /// No `resource`, or one that means the MCP server.
    fn accepts(&self, resource: Option<&str>) -> bool {
        resource.is_none_or(|resource| resource.is_empty() || self.is_mcp_resource(resource))
    }

    fn other_resource<T>(&self) -> Result<T, Refusal> {
        refused(
            "invalid_target",
            format!("The only resource here is {}.", self.mcp_resource()),
        )
    }

    /// [`Grants::check_auth_request`] once the app is known.
    fn auth_request(&self, query: &Query, client: &ClientInfo) -> Result<AuthRequest, Refusal> {
        let value = |name: &str| query.get(name).unwrap_or_default();
        let redirect_uri = value("redirect_uri");
        if !redirect_matches(&client.redirect_uris, redirect_uri) {
            return refused(
                "invalid_request",
                "The app sent a return address it has not registered.",
            );
        }
        if value("response_type") != "code" {
            return refused(
                "unsupported_response_type",
                "Only response_type=code is supported.",
            );
        }
        let challenge = value("code_challenge");
        if value("code_challenge_method") != "S256"
            || challenge.len() != 43
            || !is_base64_url(challenge)
        {
            return refused(
                "invalid_request",
                "PKCE with code_challenge_method=S256 is required.",
            );
        }
        if !self.accepts(query.get("resource")) {
            return self.other_resource();
        }
        let mut scopes: Vec<String> = Vec::new();
        for scope in words(value("scope")) {
            if !SIGN_IN_SCOPES.contains(&scope) {
                return refused(
                    "invalid_scope",
                    format!("Scopes are: {}.", SIGN_IN_SCOPES.join(" ")),
                );
            }
            if !scopes.iter().any(|known| known == scope) {
                scopes.push(scope.to_owned());
            }
        }
        if scopes.is_empty() {
            scopes = DEFAULT_SIGN_IN_SCOPES.map(str::to_owned).into();
        }
        // ChatGPT sends about 760 characters.
        let state = value("state");
        if utf16_len(state) > 2048 {
            return refused("invalid_request", "state is too long.");
        }
        Ok(AuthRequest {
            client_id: client.client_id.clone(),
            redirect_uri: redirect_uri.to_owned(),
            state: state.to_owned(),
            code_challenge: challenge.to_owned(),
            scopes,
            // Always the plain address: the other spellings are the same server.
            resource: self.mcp_resource().to_owned(),
        })
    }
}

#[cfg(test)]
#[path = "oauth_grant_tests.rs"]
pub(crate) mod tests;
