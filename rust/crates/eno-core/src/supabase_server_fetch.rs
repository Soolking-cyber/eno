//! `src/lib/supabase/server-fetch.ts`; unit `shared:lib/supabase#1`, note `shared-lib_supabase-1.md`. With it the parts of `@supabase/ssr`
//! 0.12.7 and `auth-js` 2.121.0 that read a session: its cookie, `GET /user` and the signing keys.
//!
//! Rust reads sessions and never writes, refreshes or ends one: that is the work of `eno_bridge::Bridge::session`.
#![warn(unused, clippy::all)]

use std::{
    collections::HashMap,
    fmt,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use axum::http::{HeaderMap, HeaderValue, Method, header::AUTHORIZATION};
use eno_fetch::{Bounds, Call, Failure, Fetch, HangUp, Reply};
use js_compat::{
    json,
    url::{Query, decode_component},
    value::{to_number, to_text, truthy},
};
use serde_json::Value;
use tokio::time::Instant;
use url::Url;
use uuid::Uuid;

use crate::cx::Config;

/// The gateway on the container network. Never made from a request.
pub const SUPABASE_INTERNAL_ORIGIN: &str = "http://supabase-envoy:8000";

/// The answer to a GET, body included. On the gateway it is TypeScript's own limit, after which the public address is asked.
const GET_LIMIT: Duration = Duration::from_secs(10);
/// A refresh or a sign-in may have worked although no answer came, and its token cannot be used twice: it gets time.
const TOKEN_LIMIT: Duration = Duration::from_secs(30);
const OTHER_LIMIT: Duration = Duration::from_secs(15);
const ANSWER: usize = 1024 * 1024;
const LOG_PAUSE: Duration = Duration::from_secs(60);
/// `JWKS_TTL`
const KEYS_LIVE: Duration = Duration::from_secs(600);
/// `EXPIRY_MARGIN_MS`: a token with less left counts as expired and is refreshed.
const EXPIRY_MARGIN_MS: f64 = 90_000.0;
const API_VERSION: &str = "x-supabase-api-version";
const API_VERSION_2024: &str = "2024-01-01";
/// What the auth server knows the TypeScript app by.
const CLIENT: &str = "supabase-ssr/0.12.7 createServerClient";
const BASE64_PREFIX: &str = "base64-";

/// The address on the gateway for this call, None when it goes to the public one. `flag` is `SUPABASE_INTERNAL_FETCH`, `public_url`
/// `NEXT_PUBLIC_SUPABASE_URL`.
///
/// A short list of exact paths, one method each. Everything else keeps the public way with the rules of nginx and Cloudflare on it.
#[must_use]
pub fn internal_supabase_url(
    flag: Option<&str>,
    public_url: &str,
    input: &str,
    method: &Method,
) -> Option<String> {
    let path = internal_path(flag == Some("true"), public_url, input, method)?;
    Some(format!("{SUPABASE_INTERNAL_ORIGIN}{path}"))
}

fn internal_path(on: bool, public_url: &str, input: &str, method: &Method) -> Option<String> {
    if !on {
        return None;
    }
    let (url, public) = (Url::parse(input).ok()?, Url::parse(public_url).ok()?);
    // As text: two addresses without an origin are equal in JavaScript.
    if url.origin().ascii_serialization() != public.origin().ascii_serialization() {
        return None;
    }
    let query = url.query().filter(|query| !query.is_empty());
    let listed = match url.path() {
        "/auth/v1/user" | "/auth/v1/.well-known/jwks.json" => method == Method::GET,
        "/auth/v1/logout" | "/auth/v1/verify" => method == Method::POST,
        "/auth/v1/token" => {
            let query = Query::parse(query.unwrap_or_default());
            let mut grants = query.all("grant_type");
            let grant = grants.next();
            method == Method::POST
                && matches!(grant, Some("refresh_token" | "pkce"))
                && grants.next().is_none()
        }
        _ => false,
    };
    listed.then(|| match query {
        Some(query) => format!("{}?{query}", url.path()),
        None => url.path().to_owned(),
    })
}

/// Why the auth server named no user: the error classes of `auth-js`. The server's own words are left out, because they can name a person.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    /// `AuthSessionMissingError`: no session, or the server has ended it. Sure, unlike the next one.
    #[error("no session")]
    SessionMissing,
    /// `AuthRetryableFetchError`: the server could not be asked. `status` is 0 when no usable answer came.
    #[error("the auth server could not be asked ({status})")]
    Retryable { status: u16 },
    /// `AuthApiError`: the server refused.
    #[error("the auth server answered {status} ({code:?})")]
    Api { status: u16, code: Option<String> },
    /// `AuthWeakPasswordError`
    #[error("the auth server answered {status} (weak password)")]
    WeakPassword { status: u16 },
    /// `AuthUnknownError`: an answer that is not the auth server's.
    #[error("not an answer of the auth server")]
    Unknown,
}

/// The user as the auth server has it now.
#[derive(Clone, PartialEq)]
pub struct AuthUser {
    pub id: Uuid,
    /// An empty text stays one, here and in `phone`.
    pub email: Option<String>,
    /// When the address was confirmed. Without it (or with an empty text) `email` proves nothing.
    pub email_confirmed_at: Option<String>,
    pub phone: Option<String>,
    pub phone_confirmed_at: Option<String>,
    /// Null when the answer has none.
    pub app_metadata: Value,
    pub user_metadata: Value,
}

/// It names a person.
impl fmt::Debug for AuthUser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthUser").finish_non_exhaustive()
    }
}

impl AuthUser {
    /// `data.user ?? data`
    fn read(mut answer: Value) -> Option<Self> {
        let mut user = match answer.get_mut("user").map(Value::take) {
            None | Some(Value::Null) => answer,
            Some(user) => user,
        };
        let mut whole = |name: &str| user.get_mut(name).map(Value::take).unwrap_or_default();
        let (app_metadata, user_metadata) = (whole("app_metadata"), whole("user_metadata"));
        let text = |name: &str| user.get(name)?.as_str().map(str::to_owned);
        Some(Self {
            id: Uuid::try_parse(user.get("id")?.as_str()?).ok()?,
            email: text("email"),
            email_confirmed_at: text("email_confirmed_at"),
            phone: text("phone"),
            phone_confirmed_at: text("phone_confirmed_at"),
            app_metadata,
            user_metadata,
        })
    }
}

/// The public keys the auth server signs with, each as it came.
#[derive(Clone, Debug, PartialEq)]
pub struct JwkSet {
    pub keys: Vec<Value>,
}

impl JwkSet {
    #[must_use]
    pub fn find(&self, kid: &str) -> Option<&Value> {
        self.keys.iter().find(|key| key["kid"] == kid)
    }
}

/// `supabaseServerFetch` and what the clients around it do. One for the service; a clone is the same one.
#[derive(Clone)]
pub struct SupabaseHttp(Arc<Inner>);

struct Inner {
    fetch: Fetch,
    /// For what only asks: its connections are kept.
    asks: Fetch,
    /// `NEXT_PUBLIC_SUPABASE_URL` as it is set.
    public_url: String,
    /// `<public>/auth/v1`
    auth_url: String,
    cookie_name: String,
    key: HeaderValue,
    internal: bool,
    /// [`SUPABASE_INTERNAL_ORIGIN`]; a test has its own.
    gateway: String,
    get_limit: Duration,
    fallbacks: AtomicU64,
    last_log: Mutex<Option<Instant>>,
    keys: Mutex<Option<(Instant, Arc<JwkSet>)>>,
}

impl fmt::Debug for SupabaseHttp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SupabaseHttp")
    }
}

impl SupabaseHttp {
    /// None without an address or a key: there TypeScript cannot make a client, and each route that needs one fails. An address that is no
    /// address is an error at the start.
    pub fn new(config: &Config) -> Result<Option<Self>, String> {
        let (Some(url), Some(key)) = (
            config.get("NEXT_PUBLIC_SUPABASE_URL"),
            config.get("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY"),
        ) else {
            return Ok(None);
        };
        let internal = config.get("SUPABASE_INTERNAL_FETCH") == Some("true");
        Self::build(url, key, internal, SUPABASE_INTERNAL_ORIGIN, GET_LIMIT).map(Some)
    }

    fn build(
        public_url: &str,
        key: &str,
        internal: bool,
        gateway: &str,
        get_limit: Duration,
    ) -> Result<Self, String> {
        let bad = |_| "NEXT_PUBLIC_SUPABASE_URL is not an address".to_owned();
        let slash = if public_url.trim_end().ends_with('/') {
            ""
        } else {
            "/"
        };
        let base = Url::parse(&format!("{}{slash}", js_compat::text::trim(public_url)));
        let base = base.map_err(bad)?;
        let auth_url = base.join("auth/v1").map_err(bad)?.into();
        let host = base.host_str().unwrap_or_default();
        let project = host.split('.').next().unwrap_or_default();
        Ok(Self(Arc::new(Inner {
            // Both addresses are our own settings. A connection for each POST, so that none meets one the server has given up.
            fetch: Fetch::inside(HangUp::Fails, &[base.as_str(), gateway])?,
            asks: Fetch::inside(HangUp::AsksAgain, &[base.as_str(), gateway])?,
            public_url: public_url.to_owned(),
            auth_url,
            // From the public address, also when the gateway is asked: another name would sign everybody out.
            cookie_name: format!("sb-{project}-auth-token"),
            key: HeaderValue::from_str(key)
                .map_err(|_| "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY is not a key".to_owned())?,
            internal,
            gateway: gateway.to_owned(),
            get_limit,
            fallbacks: AtomicU64::new(0),
            last_log: Mutex::new(None),
            keys: Mutex::new(None),
        })))
    }

    /// The name of the session's cookie, for [`read_session_cookie`].
    #[must_use]
    pub fn cookie_name(&self) -> &str {
        &self.0.cookie_name
    }

    /// `supabaseServerFetch(url, { method, headers, body })`: to the gateway where the call is on the list, and from there once more to the
    /// public address, if a GET got no answer or a POST no connection. An answer of any status is an answer.
    ///
    /// A POST that makes, renews or ends a session belongs into `Db::run_to_end`: dropping this future ends the call, not what the auth
    /// server does with it.
    pub async fn send(
        &self,
        method: Method,
        url: &str,
        headers: HeaderMap,
        body: Option<String>,
    ) -> Result<Reply, Failure> {
        let inner = &*self.0;
        let limit = if method == Method::GET {
            inner.get_limit
        } else if Url::parse(url).is_ok_and(|url| url.path().ends_with("/token")) {
            TOKEN_LIMIT
        } else {
            OTHER_LIMIT
        };
        let ask = |url: String| {
            let mut call = Call::new(method.clone(), url);
            if let Some(body) = &body {
                // What `fetch` calls a text, unless the headers name it.
                call = call.body("text/plain;charset=UTF-8", body.clone());
            }
            for name in headers.keys() {
                let values: Vec<_> = headers.get_all(name).iter().collect();
                let values: Vec<_> = values.iter().map(|value| value.as_bytes()).collect();
                call = call.secret(name.as_str(), values.join(&b", "[..]));
            }
            let fetch = if method == Method::GET {
                &inner.asks
            } else {
                &inner.fetch
            };
            fetch.send(call, Bounds::new(limit, ANSWER))
        };
        let path = internal_path(inner.internal, &inner.public_url, url, &method);
        let Some(path) = path else {
            return ask(url.to_owned()).await;
        };
        match ask(format!("{}{path}", inner.gateway)).await {
            Err(failure) if method == Method::GET || failure == Failure::NotConnected => {
                let reason = match failure {
                    Failure::Timeout => format!("no answer in {} ms", limit.as_millis()),
                    other => other.to_string(),
                };
                if let Some(line) = inner.fallback_line(&reason, Instant::now()) {
                    tracing::warn!("{line}");
                }
                ask(url.to_owned()).await
            }
            answer => answer,
        }
    }

    /// `auth.getUser(jwt)`: asks the auth server, so a session ended a moment ago is no session. Where TypeScript answers `{ user: null,
    /// error }`, this is the error.
    ///
    /// After [`AuthError::SessionMissing`] for a token out of a cookie TypeScript also deletes the cookies; this does not.
    pub async fn get_user(&self, access_token: &str) -> Result<AuthUser, AuthError> {
        if access_token.is_empty() {
            return Err(AuthError::SessionMissing);
        }
        let answer = self.ask("/user", access_token).await?;
        AuthUser::read(answer).ok_or(AuthError::Unknown)
    }

    /// The key a token names, kept for ten minutes. A name not among the kept keys is asked for at once, as `auth-js` does, and
    /// the caller limits how often. None when the server has no such key.
    pub async fn jwk(&self, kid: &str) -> Result<Option<Value>, AuthError> {
        let now = Instant::now();
        if let Some(key) = self.0.kept_key(kid, now) {
            return Ok(Some(key));
        }
        let keys = self.jwks().await?;
        let key = keys.find(kid).cloned();
        if !keys.keys.is_empty() {
            *self.0.keys.lock().unwrap_or_else(PoisonError::into_inner) = Some((now, keys));
        }
        Ok(key)
    }

    /// The keys, asked for now. An answer without a list has none.
    pub async fn jwks(&self) -> Result<Arc<JwkSet>, AuthError> {
        // As in `auth-js`, the key of the project stands in for a token.
        let mut answer = self.ask("/.well-known/jwks.json", "").await?;
        let keys = match answer.get_mut("keys").map(Value::take) {
            Some(Value::Array(keys)) => keys,
            _ => Vec::new(),
        };
        Ok(Arc::new(JwkSet { keys }))
    }

    async fn ask(&self, path: &str, token: &str) -> Result<Value, AuthError> {
        let nobody = AuthError::Retryable { status: 0 };
        let bearer = if token.is_empty() {
            [b"Bearer ", self.0.key.as_bytes()].concat()
        } else {
            // A header holds bytes: a character beyond them never leaves `fetch`.
            let token: Option<Vec<u8>> = token.chars().map(|c| u8::try_from(c).ok()).collect();
            [b"Bearer ", &*token.ok_or(nobody.clone())?].concat()
        };
        let mut headers = HeaderMap::new();
        let bearer = HeaderValue::from_bytes(&bearer).map_err(|_| nobody.clone())?;
        headers.insert(AUTHORIZATION, bearer);
        headers.insert("apikey", self.0.key.clone());
        headers.insert("x-client-info", HeaderValue::from_static(CLIENT));
        headers.insert(API_VERSION, HeaderValue::from_static(API_VERSION_2024));
        let url = format!("{}{path}", self.0.auth_url);
        let reply = self.send(Method::GET, &url, headers, None).await;
        let reply = reply.map_err(|_| nobody)?;
        let status = reply.status();
        let version = reply.header(API_VERSION).map(str::to_owned);
        let body = reply.bytes().await.ok();
        read_answer(status, version.as_deref(), body.as_deref())
    }
}

impl Inner {
    fn kept_key(&self, kid: &str, now: Instant) -> Option<Value> {
        let kept = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        let (since, keys) = kept.as_ref()?;
        if now.duration_since(*since) < KEYS_LIVE {
            keys.find(kid).cloned()
        } else {
            None
        }
    }

    /// Counts every one, and says so at most once a minute: a gateway that keeps failing shows without a line for each request.
    fn fallback_line(&self, reason: &str, now: Instant) -> Option<String> {
        let count = self.fallbacks.fetch_add(1, Ordering::Relaxed) + 1;
        let mut last = self.last_log.lock().unwrap_or_else(PoisonError::into_inner);
        if last.is_some_and(|last| now.duration_since(last) < LOG_PAUSE) {
            return None;
        }
        *last = Some(now);
        Some(format!(
            "[supabase-fetch] {} failed ({reason}) — used the public route; {count} fallback(s) since start",
            self.gateway
        ))
    }
}

/// `_handleRequest` and `handleError` of `auth-js`. `body` is None when it broke off.
fn read_answer(
    status: u16,
    version: Option<&str>,
    body: Option<&[u8]>,
) -> Result<Value, AuthError> {
    let body = body.and_then(|body| json::parse_bytes(body).ok());
    if (200..300).contains(&status) {
        return body.ok_or(AuthError::Retryable { status: 0 });
    }
    // Of a gateway or of Cloudflare: they say nothing about the session.
    if matches!(status, 500..=504 | 520..=530) {
        return Err(AuthError::Retryable { status });
    }
    let body = body.ok_or(AuthError::Unknown)?;
    let named = |name: &str| body.get(name)?.as_str().map(str::to_owned);
    let code = if version.is_some_and(since_2024) {
        named("code")
    } else {
        None
    };
    let code = code.or_else(|| named("error_code"));
    // Older servers name no code for this one.
    let weak = || {
        let reasons = body.get("weak_password").and_then(|w| w.get("reasons"));
        let reasons = reasons.and_then(Value::as_array);
        reasons.is_some_and(|reasons| !reasons.is_empty() && reasons.iter().all(Value::is_string))
    };
    Err(match code.as_deref() {
        Some("weak_password") => AuthError::WeakPassword { status },
        Some("session_not_found") => AuthError::SessionMissing,
        None | Some("") if weak() => AuthError::WeakPassword { status },
        _ => AuthError::Api { status, code },
    })
}

/// `parseResponseAPIVersion(…) >= 2024-01-01`: a real day, as `2024-01-01`.
fn since_2024(version: &str) -> bool {
    let shape = version.len() == 10
        && version.bytes().enumerate().all(|(at, b)| match at {
            0 => b == b'2',
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    let number =
        |at: std::ops::Range<usize>| version.get(at).and_then(|text| text.parse::<u8>().ok());
    shape
        && version >= API_VERSION_2024
        && matches!(number(5..7), Some(1..=12))
        && matches!(number(8..10), Some(1..=31))
}

/// What the cookies hold, not checked by anybody: the token in it is to be verified, or shown to the auth server.
#[derive(Clone, PartialEq)]
pub struct StoredSession {
    /// Empty where JavaScript finds the value falsy, as below.
    pub access_token: String,
    pub refresh_token: String,
    /// Seconds. None when the session names no time: such a one is never taken for expired.
    pub expires_at: Option<f64>,
    pub raw: Value,
}

/// Its secret must not reach a log.
impl fmt::Debug for StoredSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredSession").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CookieSession {
    /// Signed out, or cookies that hold no session.
    None,
    Fresh(StoredSession),
    /// Less than 90 seconds are left. TypeScript refreshes it now, and uses it as it is if that fails; Rust only uses it.
    Expiring(StoredSession),
    /// To Next with it, before the request changes anything.
    Expired(StoredSession),
}

/// The session in the visitor's cookies, as `@supabase/ssr` puts it together. `cookie_header`: every `Cookie` header, joined by `; `.
#[must_use]
pub fn read_session_cookie(cookie_header: Option<&str>, name: &str, now_ms: i64) -> CookieSession {
    let session = cookie_header.and_then(|header| stored_session(&cookies(header), name));
    let Some(session) = session else {
        return CookieSession::None;
    };
    #[allow(clippy::cast_precision_loss)] // a time in milliseconds is far below 2^53
    let now = now_ms as f64;
    // Not a number is less than nothing, so never expired.
    let left = session.expires_at.map(|at| at * 1000.0 - now);
    if left.is_none_or(|left| left.is_nan() || left >= EXPIRY_MARGIN_MS) {
        CookieSession::Fresh(session)
    } else if session.refresh_token.is_empty() {
        // `auth-js` drops a session it should refresh and cannot.
        CookieSession::None
    } else if left > Some(0.0) {
        CookieSession::Expiring(session)
    } else {
        CookieSession::Expired(session)
    }
}

fn stored_session(cookies: &HashMap<String, String>, name: &str) -> Option<StoredSession> {
    let part = |name: &str| cookies.get(name).filter(|value| !value.is_empty());
    let text = match part(name) {
        Some(whole) => whole.clone(),
        None => (0..)
            .map_while(|n| part(&format!("{name}.{n}")).cloned())
            .collect(),
    };
    let text = match text.strip_prefix(BASE64_PREFIX) {
        Some(coded) => from_base64_url(coded)?,
        None => text,
    };
    let raw = json::parse(&text).ok()?;
    let session = raw.as_object()?;
    let field = |name: &str| {
        let value = session.get(name)?;
        Some(Some(value).filter(|value| truthy(Some(value))))
    };
    let as_text = |value: Option<&Value>| value.map_or(String::new(), |v| to_text(Some(v)));
    Some(StoredSession {
        access_token: as_text(field("access_token")?),
        refresh_token: as_text(field("refresh_token")?),
        expires_at: field("expires_at")?.map(|at| to_number(Some(at))),
        raw,
    })
}

/// `RequestCookies` of Next: of two with one name the last counts, and one that cannot be decoded is not there.
fn cookies(header: &str) -> HashMap<String, String> {
    let mut found = HashMap::new();
    for (at, pair) in header.split(';').enumerate() {
        let pair = if at == 0 {
            pair
        } else {
            pair.trim_start_matches(' ')
        };
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, "true"));
        if let Some(value) = decode_component(value) {
            found.insert(name.to_owned(), value);
        }
    }
    found
}

/// `stringFromBase64URL` of `@supabase/ssr`, None where it throws. Its reading of UTF-8 is looser than Rust's: any high byte continues a
/// letter, and a letter cut off at the end is dropped.
fn from_base64_url(text: &str) -> Option<String> {
    let mut units: Vec<u16> = Vec::with_capacity(text.len());
    let (mut held, mut bits) = (0_u32, 0_u32);
    let (mut missing, mut letter) = (0_u32, 0_u32);
    for byte in text.bytes() {
        let six = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            b' ' | b'\t' | b'\n' | b'\r' | b'=' => continue,
            _ => return None,
        };
        held = (held << 6 | u32::from(six)) & 0xffff;
        bits += 6;
        if bits < 8 {
            continue;
        }
        bits -= 8;
        let byte = held >> bits & 0xff;
        if missing == 0 {
            (missing, letter) = match byte {
                0..=0x7f => (0, byte),
                0xc0..=0xdf => (1, byte & 31),
                0xe0..=0xef => (2, byte & 15),
                0xf0..=0xf7 => (3, byte & 7),
                _ => return None,
            };
        } else if byte > 0x7f {
            letter = letter << 6 | byte & 63;
            missing -= 1;
        } else {
            return None;
        }
        if missing == 0 {
            match u16::try_from(letter) {
                // Also half of a pair, which its other half may follow.
                Ok(unit) => units.push(unit),
                Err(_) => {
                    units.extend_from_slice(char::from_u32(letter)?.encode_utf16(&mut [0; 2]))
                }
            }
        }
    }
    Some(String::from_utf16_lossy(&units))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde::Deserialize;
    use serde_json::json;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    const NAME: &str = "sb-sb-auth-token";
    const USER: &str = r#"{"id":"00000000-0000-0000-0000-000000000007"}"#;

    /// What the TypeScript and its libraries answered: `oracle/x.ts` of the unit.
    #[derive(Deserialize)]
    #[allow(clippy::type_complexity)]
    #[serde(rename_all = "camelCase")]
    struct Recorded {
        now: i64,
        urls: Vec<(String, String, String, String, Option<String>)>,
        headers: Vec<(String, Vec<(String, String)>)>,
        decoded: Vec<(String, Option<String>)>,
        sessions: Vec<(String, Vec<(String, Value)>, String, u32)>,
        headers_sent: (String, Vec<(String, String)>),
        answers: Vec<(u16, Option<String>, String, Value)>,
        again: Vec<(String, String, String, Vec<String>, bool)>,
    }

    fn recorded() -> Recorded {
        let text = include_str!("../tests/fixtures/shared-lib_supabase-1.json");
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn the_same_calls_go_to_the_gateway() {
        let urls = recorded().urls;
        assert!(urls.iter().filter(|case| case.4.is_some()).count() > 20);
        for (flag, public, input, method, expected) in urls {
            let method = Method::from_bytes(method.as_bytes()).unwrap();
            let got = internal_supabase_url(Some(&flag), &public, &input, &method);
            assert_eq!(got, expected, "{flag} {public} {method} {input}");
        }
        let user = "https://sb.eno.vn/auth/v1/user";
        assert_eq!(internal_supabase_url(None, user, user, &Method::GET), None);
    }

    #[test]
    fn a_cookie_header_is_read_as_next_reads_it() {
        for (header, expected) in recorded().headers {
            assert_eq!(
                cookies(&header),
                expected.into_iter().collect(),
                "{header:?}"
            );
        }
    }

    #[test]
    fn base64_is_read_as_supabase_reads_it() {
        for (text, expected) in recorded().decoded {
            assert_eq!(from_base64_url(&text), expected, "{text:?}");
        }
    }

    /// TypeScript was watched from outside: whether it asked for a refresh (always refused), and with which token it then asked for the user.
    #[test]
    fn a_session_is_the_one_typescript_finds() {
        let recorded = recorded();
        for (header, calls, _, _) in recorded.sessions {
            let read = read_session_cookie(Some(&header), NAME, recorded.now);
            let refresh =
                |s: &StoredSession| ("refresh".to_owned(), s.raw["refresh_token"].clone());
            let user = |s: &StoredSession| {
                // What no header can hold was found, and never sent.
                let sent = s.access_token.chars().all(|c| c != '\n' && c < '\u{100}');
                (sent && !s.access_token.is_empty()).then(|| {
                    (
                        "user".to_owned(),
                        json!(format!("Bearer {}", s.access_token)),
                    )
                })
            };
            let expected = match &read {
                CookieSession::None => vec![],
                CookieSession::Fresh(s) => user(s).into_iter().collect(),
                CookieSession::Expiring(s) => [refresh(s)].into_iter().chain(user(s)).collect(),
                CookieSession::Expired(s) => vec![refresh(s)],
            };
            assert_eq!(calls, expected, "{header}");
        }
        assert_eq!(read_session_cookie(None, NAME, 0), CookieSession::None);
    }

    #[test]
    fn an_answer_means_what_it_means_to_auth_js() {
        for (status, version, body, expected) in recorded().answers {
            // These two were sent without a body.
            let sent = if matches!(status, 204 | 304) {
                ""
            } else {
                &body
            };
            let version = version.as_deref().map(str::trim);
            let got = read_answer(status, version, Some(sent.as_bytes()));
            let case = format!("{status} {version:?} {body}");
            if let Some(user) = expected.get("user") {
                // Deliberate: without an id it is nobody.
                let read = AuthUser::read(got.unwrap());
                let id = user["id"].as_str().and_then(|id| Uuid::try_parse(id).ok());
                assert_eq!(read.as_ref().map(|read| read.id), id, "{case}");
                if let Some(read) = read {
                    assert_eq!(read.email.as_deref(), user["email"].as_str(), "{case}");
                    assert_eq!(read.phone.as_deref(), user["phone"].as_str(), "{case}");
                    let at = user["email_confirmed_at"].as_str();
                    assert_eq!(read.email_confirmed_at.as_deref(), at, "{case}");
                    let at = user["phone_confirmed_at"].as_str();
                    assert_eq!(read.phone_confirmed_at.as_deref(), at, "{case}");
                    assert_eq!(read.app_metadata, user["app_metadata"], "{case}");
                    assert_eq!(read.user_metadata, user["user_metadata"], "{case}");
                }
                continue;
            }
            if expected.get("thrown").is_some() {
                assert_eq!(AuthUser::read(got.unwrap()), None, "{case}");
                continue;
            }
            let (name, status, code) = match got.unwrap_err() {
                AuthError::SessionMissing => ("AuthSessionMissingError", json!(400), None),
                AuthError::Retryable { status } => ("AuthRetryableFetchError", json!(status), None),
                AuthError::Api { status, code } => ("AuthApiError", json!(status), code),
                AuthError::WeakPassword { status } => {
                    let code = Some("weak_password".to_owned());
                    ("AuthWeakPasswordError", json!(status), code)
                }
                AuthError::Unknown => ("AuthUnknownError", Value::Null, None),
            };
            let got = json!({ "error": name, "status": status, "code": code });
            assert_eq!(got, expected, "{case}");
        }
        let broken = read_answer(200, None, None);
        assert_eq!(broken, Err(AuthError::Retryable { status: 0 }));
        assert_eq!(read_answer(401, None, None), Err(AuthError::Unknown));
    }

    #[derive(Clone, Copy)]
    enum Does {
        Answers(u16, &'static str),
        HangsUp,
        Waits,
    }

    /// A server that does the same with every call. Keeps what it got.
    async fn server(does: Does) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = asked.clone();
        tokio::spawn(async move {
            let mut open = Vec::new();
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut got = vec![0; 65536];
                let size = stream.read(&mut got).await.unwrap();
                let got = String::from_utf8_lossy(&got[..size]).into_owned();
                kept.lock().unwrap().push(got);
                match does {
                    Does::Answers(status, body) => {
                        let size = body.len();
                        let answer = format!(
                            "HTTP/1.1 {status} X\r\nX-Supabase-Api-Version: 2024-01-01\r\nContent-Length: {size}\r\n\r\n{body}"
                        );
                        stream.write_all(answer.as_bytes()).await.unwrap();
                    }
                    Does::HangsUp => {}
                    Does::Waits => open.push(stream),
                }
            }
        });
        (base, asked)
    }

    fn client(public: &str, gateway: &str) -> SupabaseHttp {
        let limit = Duration::from_millis(300);
        SupabaseHttp::build(public, "sb_publishable_test_only", true, gateway, limit).unwrap()
    }

    #[tokio::test]
    async fn a_failed_call_is_sent_again_where_typescript_does() {
        const OK: Does = Does::Answers(200, "ok");
        for (path, method, kind, calls, worked) in recorded().again {
            let (public, public_asked) = server(OK).await;
            let (gateway, gateway_asked) = server(Does::HangsUp).await;
            let none = "http://127.0.0.1:1".to_owned();
            let refused = kind == "NotConnected";
            let supabase = client(&public, if refused { &none } else { &gateway });
            let method = Method::from_bytes(method.as_bytes()).unwrap();
            let body = (method == Method::POST).then(|| "{}".to_owned());
            // A question meets a kept connection that the gateway has given up, so it is put to it once more.
            let times = match (refused, method == Method::GET) {
                (true, _) => 0,
                (false, true) => 2,
                (false, false) => 1,
            };
            let case = format!("{method} {path} {kind}");
            let url = format!("{public}{path}");
            let got = supabase.send(method, &url, HeaderMap::new(), body).await;
            let public_calls = calls.iter().filter(|call| *call == "public").count();
            if calls[0] == "public" {
                // Not on the list. There the recorded failure was the public address's own: here it answers.
                assert_eq!(public_calls, 1, "{case}");
                assert!(got.is_ok(), "{case}");
                assert!(gateway_asked.lock().unwrap().is_empty(), "{case}");
            } else {
                assert_eq!(got.is_ok(), worked, "{case}");
                assert_eq!(gateway_asked.lock().unwrap().len(), times, "{case}");
            }
            assert_eq!(public_asked.lock().unwrap().len(), public_calls, "{case}");
        }
    }

    /// Questions one after the other share a connection; what changes something has its own.
    #[tokio::test]
    async fn only_questions_reuse_a_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let opened = Arc::new(AtomicU64::new(0));
        let count = opened.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::Relaxed);
                tokio::spawn(async move {
                    let mut got = vec![0; 65536];
                    while stream.read(&mut got).await.is_ok_and(|size| size > 0) {
                        let size = USER.len();
                        let answer =
                            format!("HTTP/1.1 200 X\r\nContent-Length: {size}\r\n\r\n{USER}");
                        stream.write_all(answer.as_bytes()).await.unwrap();
                    }
                });
            }
        });
        let supabase = client("http://127.0.0.1:1", &base);
        for _ in 0..5 {
            assert!(supabase.get_user("t").await.is_ok());
        }
        assert_eq!(opened.load(Ordering::Relaxed), 1);
        for _ in 0..2 {
            let url = "http://127.0.0.1:1/auth/v1/token?grant_type=refresh_token";
            let post = supabase.send(Method::POST, url, HeaderMap::new(), Some("{}".into()));
            assert!(post.await.unwrap().bytes().await.is_ok());
        }
        assert_eq!(opened.load(Ordering::Relaxed), 3);
    }

    #[tokio::test]
    async fn only_a_get_that_waits_too_long_goes_to_the_public_address() {
        let (public, asked) = server(Does::Answers(200, USER)).await;
        let (gateway, _) = server(Does::Waits).await;
        assert!(client(&public, &gateway).get_user("t").await.is_ok());
        assert_eq!(asked.lock().unwrap().len(), 1);
        // A POST waits on. Leaving it is no reason to send it again.
        let supabase = client(&public, &gateway);
        let url = format!("{public}/auth/v1/token?grant_type=refresh_token");
        let post = supabase.send(Method::POST, &url, HeaderMap::new(), Some("{}".into()));
        let waited = tokio::time::timeout(Duration::from_millis(700), post).await;
        assert!(waited.is_err());
        assert_eq!(asked.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_status_is_an_answer() {
        let (public, asked) = server(Does::Answers(200, USER)).await;
        let (gateway, _) = server(Does::Answers(502, "bad gateway")).await;
        let got = client(&public, &gateway).get_user("t").await;
        assert_eq!(got, Err(AuthError::Retryable { status: 502 }));
        let (gateway, _) = server(Does::Answers(403, r#"{"code":"session_not_found"}"#)).await;
        let got = client(&public, &gateway).get_user("t").await;
        assert_eq!(got, Err(AuthError::SessionMissing));
        assert!(asked.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_auth_server_gets_the_headers_of_the_typescript_client() {
        let (gateway, asked) = server(Does::Answers(200, USER)).await;
        let supabase = client("https://sb.eno.vn", &gateway);
        assert_eq!(supabase.cookie_name(), NAME);
        assert_eq!(
            supabase.get_user("at.x.y").await.unwrap().id,
            Uuid::from_u128(7)
        );
        let asked = asked.lock().unwrap()[0].to_lowercase();
        let (address, headers) = recorded().headers_sent;
        let path = address.strip_prefix(SUPABASE_INTERNAL_ORIGIN).unwrap();
        assert!(asked.starts_with(&format!("get {path} http/1.1\r\n")));
        assert_eq!(headers.len(), 4);
        for (name, value) in headers {
            let line = format!("\r\n{name}: {}\r\n", value.to_lowercase());
            assert!(asked.contains(&line), "{line}");
        }
    }

    #[tokio::test]
    async fn a_token_no_header_can_hold_is_never_sent() {
        let (gateway, asked) = server(Does::Answers(200, USER)).await;
        let supabase = client(&gateway, &gateway);
        for token in ["a\nb", "ấ"] {
            let got = supabase.get_user(token).await;
            assert_eq!(got, Err(AuthError::Retryable { status: 0 }));
        }
        assert_eq!(supabase.get_user("").await, Err(AuthError::SessionMissing));
        assert!(asked.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_body_keeps_the_type_its_headers_name() {
        let (public, asked) = server(Does::Answers(200, "")).await;
        let supabase = client(&public, &public);
        let url = format!("{public}/auth/v1/otp");
        let mut headers = HeaderMap::new();
        for _ in 0..2 {
            let sent = supabase.send(Method::POST, &url, headers.clone(), Some("{}".into()));
            sent.await.unwrap();
            headers.insert("content-type", HeaderValue::from_static("application/json"));
        }
        let asked = asked.lock().unwrap();
        assert!(asked[0].contains("content-type: text/plain;charset=UTF-8\r\n"));
        assert!(asked[1].contains("content-type: application/json\r\n"));
        assert!(!asked[1].contains("text/plain") && asked[1].ends_with("\r\n\r\n{}"));
    }

    #[tokio::test]
    async fn keys_are_kept_and_an_unknown_one_is_asked_for() {
        let (gateway, asked) = server(Does::Answers(200, r#"{"keys":[{"kid":"a","x":1}]}"#)).await;
        let supabase = client("https://sb.eno.vn", &gateway);
        for (kid, found, calls) in [
            ("a", true, 1),
            ("a", true, 1),
            ("b", false, 2),
            ("a", true, 2),
        ] {
            assert_eq!(supabase.jwk(kid).await.unwrap().is_some(), found);
            assert_eq!(asked.lock().unwrap().len(), calls);
        }
        assert!(asked.lock().unwrap()[0].contains("Bearer sb_publishable_test_only\r\n"));
        if let Some((since, _)) = supabase.0.keys.lock().unwrap().as_mut() {
            *since = since.checked_sub(KEYS_LIVE).unwrap();
        }
        assert!(supabase.jwk("a").await.unwrap().is_some());
        assert_eq!(asked.lock().unwrap().len(), 3);

        for body in ["{}", "null", r#"{"keys":[]}"#] {
            let (gateway, asked) = server(Does::Answers(200, body)).await;
            let supabase = client("https://sb.eno.vn", &gateway);
            for calls in 1..=2 {
                assert_eq!(supabase.jwk("a").await, Ok(None));
                assert_eq!(asked.lock().unwrap().len(), calls);
            }
        }
    }

    #[test]
    fn fallbacks_are_counted_and_logged_once_a_minute() {
        let supabase = client("https://sb.eno.vn", SUPABASE_INTERNAL_ORIGIN);
        let start = Instant::now();
        let line = |after: u64| {
            supabase
                .0
                .fallback_line("no answer in 10000 ms", start + Duration::from_secs(after))
        };
        let expected = |count| {
            format!(
                "[supabase-fetch] http://supabase-envoy:8000 failed (no answer in 10000 ms) — used the public route; {count} fallback(s) since start"
            )
        };
        assert_eq!(line(0), Some(expected(1)));
        assert_eq!((line(1), line(59)), (None, None));
        assert_eq!(line(60), Some(expected(4)));
    }

    #[test]
    fn a_client_needs_an_address_and_a_key() {
        let config = |url: &str, key: &str| {
            Config::new([
                ("NEXT_PUBLIC_SUPABASE_URL".to_owned(), url.to_owned()),
                (
                    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".to_owned(),
                    key.to_owned(),
                ),
            ])
        };
        assert!(SupabaseHttp::new(&config("", "k")).unwrap().is_none());
        assert!(
            SupabaseHttp::new(&config("https://sb.eno.vn", ""))
                .unwrap()
                .is_none()
        );
        assert!(SupabaseHttp::new(&config("sb.eno.vn", "k")).is_err());
        assert!(SupabaseHttp::new(&config("https://sb.eno.vn", "a\nb")).is_err());
        for (url, name) in [
            ("https://sb.eno.vn/", NAME),
            ("http://127.0.0.1:54321", "sb-127-auth-token"),
        ] {
            let supabase = SupabaseHttp::new(&config(url, "k")).unwrap().unwrap();
            assert_eq!(supabase.cookie_name(), name);
            assert!(!supabase.0.internal);
        }
    }

    #[test]
    fn a_person_and_a_token_are_not_printed() {
        let user = json!({ "id": Uuid::nil().to_string(), "email": "word@example.test" });
        let session = json!({ "access_token": "word", "refresh_token": "word", "expires_at": 1 });
        let session = read_session_cookie(Some(&format!("{NAME}={session}")), NAME, 0);
        assert!(matches!(session, CookieSession::Expiring(_)));
        assert!(!format!("{:?} {session:?}", AuthUser::read(user).unwrap()).contains("word"));
    }
}
