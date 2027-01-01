//! The half of `createSupabaseServer()` (`src/lib/supabase/server.ts`) that writes: what `auth-js` 2.121.0 does to a session, `@supabase/ssr`
//! 0.12.7 to its cookies and Next to the answer. Unit `area:page-_lang_#1`; the other routes that sign somebody in use it too.
//!
//! ⚠️ On purpose unlike `auth-js`: a new sign-in does not also renew the old session of the cookies when that one has ended or ends soon. The
//! new session wins there too, so the question would only spend a token.
//!
//! ⛔ Whoever holds a [`SessionJar`] puts it on the answer whatever the route says: a renewed session that does not reach the browser is
//! lost. ⛔ And works inside [`eno_db::Db::run_to_end`]: a code and a refresh token count once.
#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::BTreeMap, fmt, net::IpAddr};

use axum::{
    http::{
        HeaderMap, HeaderValue, Method,
        header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, SET_COOKIE},
    },
    response::Response,
};
use eno_base::{
    auth_policy::OnboardingState,
    log::{ErrorInfo, Severity},
};
use eno_bridge::Who;
use eno_core::{
    cx::{Config, Cx, Error},
    supabase_cookie_options::auth_cookie_secure,
    supabase_server_fetch::{AuthError, SupabaseHttp},
};
use eno_db::{DbError, DbTime, sqlx};
use eno_guard::bare_500;
use eno_session::admin::Caller;
use js_compat::{
    base64, json,
    text::trim,
    url::{decode_component, encode_component},
    value::{to_number, truthy},
};
use serde_json::{Map, Value, json as value};
use url::Url;
use uuid::Uuid;

use crate::{auth_finish::finish_sign_in, native_auth::cookie_line};

/// What the client of the TypeScript calls itself.
const CLIENT: &str = "supabase-ssr/0.12.7 createServerClient";
/// A session with less left is renewed before it is used.
const MARGIN_MS: f64 = 90_000.0;
/// 400 days, the most a browser keeps a cookie.
const COOKIE_LIFE: i64 = 400 * 24 * 60 * 60;
/// The longest value of one cookie; a longer one is cut into numbered pieces.
const PIECE: usize = 3180;
const CODED: &str = "base64-";

/// The auth server and our key for it. One for the service.
#[derive(Clone, Debug)]
pub struct AuthServer {
    http: SupabaseHttp,
    url: String,
    /// `Bearer <key>`
    key: HeaderValue,
    secure: bool,
}

impl AuthServer {
    /// None where [`SupabaseHttp::new`] gives none.
    pub fn new(config: &Config) -> Result<Option<Self>, String> {
        let Some(http) = SupabaseHttp::new(config)? else {
            return Ok(None);
        };
        let setting = |name| config.get(name).unwrap_or_default();
        let base = trim(setting("NEXT_PUBLIC_SUPABASE_URL")).trim_end_matches('/');
        let url = Url::parse(&format!("{base}/auth/v1")).map_err(|error| error.to_string())?;
        let key = setting("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY");
        let mut key =
            HeaderValue::from_str(&format!("Bearer {key}")).map_err(|error| error.to_string())?;
        key.set_sensitive(true);
        let on = |name| config.get(name) == Some("1");
        let production = config.get("NODE_ENV") != Some("development");
        let local = on("LOCAL_AUTH") || on("NEXT_PUBLIC_LOCAL_AUTH");
        Ok(Some(Self {
            http,
            url: url.into(),
            key,
            secure: auth_cookie_secure(None, production, local),
        }))
    }

    /// `_request` of `auth-js`. `token`: the visitor's, in the place of our key.
    async fn ask(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<&Value>,
    ) -> Result<Value, AuthError> {
        let nobody = AuthError::Retryable { status: 0 };
        let bearer = match token {
            Some(token) => HeaderValue::from_str(&format!("Bearer {token}")).ok(),
            None => Some(self.key.clone()),
        };
        let key = HeaderValue::from_bytes(&self.key.as_bytes()["Bearer ".len()..]);
        let (Some(bearer), Ok(key)) = (bearer, key) else {
            return Err(nobody);
        };
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, bearer);
        headers.insert("apikey", key);
        headers.insert("x-client-info", HeaderValue::from_static(CLIENT));
        headers.insert(
            "x-supabase-api-version",
            HeaderValue::from_static("2024-01-01"),
        );
        if method != Method::GET {
            let kind = HeaderValue::from_static("application/json;charset=UTF-8");
            headers.insert(CONTENT_TYPE, kind);
        }
        let body = body.map(json::stringify).transpose();
        let body = body.map_err(|_| nobody.clone())?;
        let url = format!("{}{path}", self.url);
        let reply = self.http.send(method, &url, headers, body);
        let reply = reply.await.map_err(|_| nobody.clone())?;
        let (ok, status) = (reply.ok(), reply.status());
        // Of a gateway: it says nothing about the session.
        if matches!(status, 500..=504 | 520..=530) {
            return Err(AuthError::Retryable { status });
        }
        let body = reply.bytes().await.ok();
        let body = body.and_then(|body| json::parse_bytes(&body).ok());
        if ok {
            return body.ok_or(nobody);
        }
        let body = body.ok_or(AuthError::Unknown)?;
        let named = |name: &str| body.get(name)?.as_str().map(str::to_owned);
        Err(match named("code").or_else(|| named("error_code")) {
            Some(code) if code == "session_not_found" => AuthError::SessionMissing,
            code => AuthError::Api { status, code },
        })
    }
}

/// Why there is no session. The server's own words are left out: they can name a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JarError {
    /// What `auth-js` returns as `error`.
    Auth(AuthError),
    /// What it throws: the answer `null`.
    Thrown,
}

impl From<AuthError> for JarError {
    fn from(error: AuthError) -> Self {
        Self::Auth(error)
    }
}

impl fmt::Display for JarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auth(error) => error.fmt(f),
            Self::Thrown => f.write_str("the auth server answered null"),
        }
    }
}

impl JarError {
    /// For a log line: the `status` of the TypeScript, and why.
    pub(crate) fn context(&self) -> Map<String, Value> {
        let status = match self {
            Self::Auth(AuthError::SessionMissing) => Some(400),
            Self::Auth(
                AuthError::Retryable { status }
                | AuthError::Api { status, .. }
                | AuthError::WeakPassword { status },
            ) => Some(*status),
            Self::Auth(AuthError::Unknown) | Self::Thrown => None,
        };
        let status = status.map(|status| ("status".to_owned(), value!(status)));
        let why = ("why".to_owned(), value!(self.to_string()));
        status.into_iter().chain([why]).collect()
    }
}

/// Somebody has signed in. Both as the auth server wrote them.
#[derive(Clone, PartialEq)]
pub struct SignedIn {
    /// Null when the answer names none.
    pub user: Value,
    pub session: Option<Value>,
}

/// It holds a session and names a person.
impl fmt::Debug for SignedIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignedIn").finish_non_exhaustive()
    }
}

impl SignedIn {
    /// `_sessionResponse`
    fn read(answer: Value) -> Result<Self, JarError> {
        if answer.is_null() {
            return Err(JarError::Thrown);
        }
        let whole = ["access_token", "refresh_token", "expires_in"];
        let whole = whole.iter().all(|name| truthy(answer.get(name)));
        let session = whole.then(|| {
            let mut session = answer.clone();
            if !truthy(session.get("expires_at")) {
                let life = to_number(session.get("expires_in"));
                session["expires_at"] = value!(((now_ms() / 1000.0).round() + life));
            }
            session
        });
        let user = match answer.get("user") {
            Some(user) if !user.is_null() => user.clone(),
            _ if answer.get("id").is_some_and(Value::is_string) => answer,
            _ => Value::Null,
        };
        Ok(Self { user, session })
    }

    /// Where the TypeScript wants both.
    fn whole(self) -> Result<Self, JarError> {
        if self.session.is_some() && truthy(Some(&self.user)) {
            return Ok(self);
        }
        Err(AuthError::Api {
            status: 500,
            code: None,
        }
        .into())
    }

    /// Whether the session carries a key to the person's account at the provider.
    #[must_use]
    pub fn has_provider_token(&self) -> bool {
        let session = self.session.as_ref();
        ["provider_token", "provider_refresh_token"]
            .iter()
            .any(|name| truthy(session.and_then(|session| session.get(name))))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    None,
    Set,
    Removed,
    /// By [`SessionJar::expire_sessions`], which writes no other attributes.
    Expired,
}

struct Cookie {
    name: String,
    value: String,
    change: Change,
}

/// The visitor's cookies during one request, and what becomes of them.
pub struct SessionJar {
    server: AuthServer,
    /// `cookies()` of Next. A removed one stays, empty.
    cookies: Vec<Cookie>,
    /// Every name in the header, also of a cookie that cannot be decoded.
    sent: Vec<String>,
    /// What `auth-js` has stored since. None: removed.
    items: BTreeMap<String, Option<String>>,
    /// The refresh token that did not work: it is not tried again.
    refused: Option<(String, JarError)>,
    /// From Next, when it made the profile.
    more: Vec<HeaderValue>,
}

/// It holds a session.
impl fmt::Debug for SessionJar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionJar").finish_non_exhaustive()
    }
}

#[allow(clippy::cast_precision_loss)] // a time in milliseconds is far below 2^53
fn now_ms() -> f64 {
    DbTime::now().millis() as f64
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).unwrap_or_default()
}

impl SessionJar {
    #[must_use]
    pub fn new(server: &AuthServer, headers: &HeaderMap) -> Self {
        // Its bytes are one character each, as Next gets them.
        let lines = headers.get_all(COOKIE).iter();
        let lines: Vec<String> = lines
            .map(|line| line.as_bytes().iter().copied().map(char::from).collect())
            .collect();
        let line = lines.join("; ");
        let mut jar = Self {
            server: server.clone(),
            cookies: Vec::new(),
            sent: Vec::new(),
            items: BTreeMap::new(),
            refused: None,
            more: Vec::new(),
        };
        for (at, pair) in line.split(';').enumerate() {
            let pair = if at == 0 {
                pair
            } else {
                pair.trim_start_matches(' ')
            };
            if pair.is_empty() {
                continue;
            }
            let (name, value) = pair.split_once('=').unwrap_or((pair, "true"));
            jar.sent.push(name.to_owned());
            if let Some(value) = decode_component(value) {
                jar.put(name, value, Change::None);
            }
        }
        jar
    }

    // ── The cookies ──

    fn put(&mut self, name: &str, value: String, change: Change) {
        match self.cookies.iter_mut().find(|cookie| cookie.name == name) {
            Some(cookie) => (cookie.value, cookie.change) = (value, change),
            None => self.cookies.push(Cookie {
                name: name.to_owned(),
                value,
                change,
            }),
        }
    }

    fn cookie(&self, name: &str) -> Option<&str> {
        let cookie = self.cookies.iter().find(|cookie| cookie.name == name)?;
        Some(&*cookie.value).filter(|value| !value.is_empty())
    }

    /// `getItem` of `@supabase/ssr` and `getItemAsync` of `auth-js`. What cannot be read is not there.
    fn item(&self, key: &str) -> Option<Value> {
        if let Some(stored) = self.items.get(key) {
            return json::parse(stored.as_deref()?).ok();
        }
        let whole = self.cookie(key).map(str::to_owned);
        let whole = whole.unwrap_or_else(|| {
            let pieces = (0..).map_while(|n| self.cookie(&format!("{key}.{n}")));
            pieces.collect()
        });
        let Some(coded) = whole.strip_prefix(CODED) else {
            return json::parse(&whole).ok();
        };
        let known = |b: u8| b.is_ascii_alphanumeric() || b"-_ \t\r\n=".contains(&b);
        if !coded.bytes().all(known) {
            return None;
        }
        let coded = coded.replace('=', "");
        json::parse_bytes(&base64::decode_lenient(&coded)).ok()
    }

    fn store(&mut self, key: &str, item: &Value) {
        if let Ok(item) = json::stringify(item) {
            self.items.insert(key.to_owned(), Some(item));
        }
    }

    /// `applyServerStorage`: writes what was stored into the cookies.
    fn apply(&mut self) {
        let (mut removed, mut set) = (Vec::new(), Vec::new());
        for (key, item) in &self.items {
            let pieces = item
                .as_ref()
                .map(|item| pieces(key, item))
                .unwrap_or_default();
            let old = self.cookies.iter().map(|cookie| &cookie.name);
            let old = old.filter(|name| is_piece_of(name, key));
            let old = old.filter(|name| !pieces.iter().any(|(new, _)| new == *name));
            removed.extend(old.cloned());
            set.extend(pieces);
        }
        for name in removed {
            self.put(&name, String::new(), Change::Removed);
        }
        for (name, value) in set {
            if self.cookie(&name) != Some(&value) {
                self.put(&name, value, Change::Set);
            }
        }
    }

    /// Every cookie of a session, of this auth server or an earlier one, whatever a sign-out managed: those the visitor sent and those
    /// written since.
    pub fn expire_sessions(&mut self) {
        let known = self.cookies.iter().map(|cookie| cookie.name.clone());
        let names: Vec<String> = self.sent.iter().cloned().chain(known).collect();
        for name in names.iter().filter(|name| is_session(name)) {
            self.put(name, String::new(), Change::Expired);
        }
    }

    /// The cookies as the browser will send them after this answer.
    #[must_use]
    pub fn request_headers(&self) -> HeaderMap {
        let pairs = self
            .cookies
            .iter()
            .filter(|cookie| !cookie.value.is_empty());
        let pairs =
            pairs.map(|cookie| format!("{}={}", cookie.name, encode_component(&cookie.value)));
        let pairs: Vec<String> = pairs.collect();
        let mut headers = HeaderMap::new();
        // A name is one byte for each character.
        let line: Option<Vec<u8>> = pairs
            .join("; ")
            .chars()
            .map(|c| u8::try_from(c).ok())
            .collect();
        if let Some(Ok(line)) = line.map(|line| HeaderValue::from_bytes(&line)) {
            headers.insert(COOKIE, line);
        }
        headers
    }

    /// One `Set-Cookie` for each cookie that changed, with its last value.
    pub fn put_on(self, answer: &mut Response) {
        let secure = if self.server.secure { "; Secure" } else { "" };
        // ⛔ Not HttpOnly: the browser reads its session from them.
        let more = format!("{secure}; SameSite=lax");
        let lines = self
            .cookies
            .iter()
            .filter_map(|cookie| match cookie.change {
                Change::None => None,
                Change::Set => cookie_line(&cookie.name, &cookie.value, COOKIE_LIFE, &more),
                Change::Removed => cookie_line(&cookie.name, "", 0, &more),
                Change::Expired => cookie_line(&cookie.name, "", 0, ""),
            });
        for line in lines.chain(self.more) {
            answer.headers_mut().append(SET_COOKIE, line);
        }
    }

    // ── The session ──

    fn save(&mut self, session: &Value) {
        let key = self.server.http.cookie_name().to_owned();
        self.store(&key, session);
        self.apply();
    }

    /// `_removeSession`: with it go the verifiers of the sign-ins that were started.
    fn remove_session(&mut self) {
        let key = self.server.http.cookie_name().to_owned();
        self.refused = None;
        let flows = format!("{key}-flows-code-verifier");
        let index = self.item(&flows);
        let index = index
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        let index = index.filter_map(Value::as_str).filter(|id| is_flow(id));
        let slots = index.map(|id| format!("{key}-flow-{id}-code-verifier"));
        let more = ["", "-code-verifier", "-user"].map(|end| format!("{key}{end}"));
        let gone: Vec<String> = slots.chain(more).chain([flows]).collect();
        self.items.extend(gone.into_iter().map(|key| (key, None)));
        self.apply();
    }

    /// `getSession()`: the session of the cookies, renewed when it ends soon. One that cannot be renewed counts until it has ended.
    async fn load(&mut self) -> Result<Option<Value>, JarError> {
        let key = self.server.http.cookie_name().to_owned();
        let Some(session) = self.item(&key).filter(|item| !item.is_null()) else {
            return Ok(None);
        };
        let has = |name: &&str| session.get(name).is_some();
        if !["access_token", "refresh_token", "expires_at"]
            .iter()
            .all(has)
        {
            self.remove_session();
            return Ok(None);
        }
        let ends = session.get("expires_at");
        let left = to_number(ends) * 1000.0 - now_ms();
        // An end that is no number never comes.
        if !truthy(ends) || left.is_nan() || left >= MARGIN_MS {
            return Ok(Some(session));
        }
        match self.renew(text(&session, "refresh_token")).await {
            Ok(session) => Ok(Some(session)),
            // Not an answer about this session: thrown before anything was asked.
            Err(error) if text(&session, "refresh_token").is_empty() => Err(error),
            Err(JarError::Thrown) => Err(JarError::Thrown),
            Err(error) if self.still_lives() => {
                tracing::debug!(%error, "a session was not renewed");
                Ok(self.item(&key))
            }
            Err(error) => Err(error),
        }
    }

    fn still_lives(&self) -> bool {
        let session = self.item(self.server.http.cookie_name());
        let ends = session
            .as_ref()
            .and_then(|session| session.get("expires_at"));
        truthy(ends) && to_number(ends) * 1000.0 > now_ms()
    }

    /// `_callRefreshToken`. ⚠️ Asked once (DECISIONS-2, 50): `auth-js` repeats it for half a minute while the auth server is down, and a
    /// refresh token counts once.
    async fn renew(&mut self, token: &str) -> Result<Value, JarError> {
        if token.is_empty() {
            return Err(AuthError::SessionMissing.into());
        }
        if let Some((refused, error)) = &self.refused
            && refused == token
        {
            return Err(error.clone());
        }
        let body = value!({ "refresh_token": token });
        let path = "/token?grant_type=refresh_token";
        let answer = self.server.ask(Method::POST, path, None, Some(&body)).await;
        let answer = answer.map_err(JarError::from);
        let session = answer.and_then(SignedIn::read).and_then(|answer| {
            let session = answer.session;
            session.ok_or(JarError::Auth(AuthError::SessionMissing))
        });
        match session {
            Ok(session) => {
                self.save(&session);
                self.refused = None;
                Ok(session)
            }
            Err(JarError::Thrown) => Err(JarError::Thrown),
            Err(error) => {
                let down = matches!(error, JarError::Auth(AuthError::Retryable { .. }));
                if !down && !self.still_lives() {
                    self.remove_session();
                }
                self.refused = Some((token.to_owned(), error.clone()));
                Err(error)
            }
        }
    }

    /// `exchangeCodeForSession(code)`, with the verifier from the visitor's cookie.
    pub async fn exchange_code(&mut self, code: &str) -> Result<SignedIn, JarError> {
        let key = format!("{}-code-verifier", self.server.http.cookie_name());
        let kept = self.item(&key);
        let verifier = kept.as_ref().and_then(Value::as_str).unwrap_or_default();
        // Behind a slash stands what the sign-in is for.
        let verifier = verifier.split('/').next().unwrap_or_default();
        let answer = if verifier.is_empty() {
            Err(AuthError::Api {
                status: 400,
                code: Some("pkce_code_verifier_not_found".to_owned()),
            })
        } else {
            let body = value!({ "auth_code": code, "code_verifier": verifier });
            let path = "/token?grant_type=pkce";
            self.server.ask(Method::POST, path, None, Some(&body)).await
        };
        // The browser hears of it together with the session: a verifier whose code failed stays there.
        self.items.insert(key, None);
        let signed_in = SignedIn::read(answer?)?.whole()?;
        self.keep(&signed_in);
        Ok(signed_in)
    }

    /// `signInWithIdToken`. ⚠️ `nonce` as it was made, not its hash: the auth server hashes it.
    pub async fn sign_in_with_id_token(
        &mut self,
        provider: &str,
        token: &str,
        nonce: &str,
    ) -> Result<SignedIn, JarError> {
        let body = value!({
            "provider": provider, "id_token": token, "nonce": nonce, "gotrue_meta_security": {},
        });
        let path = "/token?grant_type=id_token";
        let answer = self
            .server
            .ask(Method::POST, path, None, Some(&body))
            .await?;
        let signed_in = SignedIn::read(answer)?.whole()?;
        self.keep(&signed_in);
        Ok(signed_in)
    }

    /// `verifyOtp({ type, token_hash })`. The answer can do without a session.
    pub async fn verify_otp(&mut self, kind: &str, token_hash: &str) -> Result<SignedIn, JarError> {
        let body = value!({ "type": kind, "token_hash": token_hash, "gotrue_meta_security": {} });
        let answer = self
            .server
            .ask(Method::POST, "/verify", None, Some(&body))
            .await?;
        let signed_in = SignedIn::read(answer)?;
        self.keep(&signed_in);
        Ok(signed_in)
    }

    fn keep(&mut self, signed_in: &SignedIn) {
        if let Some(session) = &signed_in.session {
            self.save(session);
        }
    }

    /// `setSession`: saves a session made anew of these two and the user, so without anything else that was in it. The answer is the user, null
    /// when the auth server renewed the session and named none.
    pub async fn set_session(&mut self, access: &str, refresh: &str) -> Result<Value, JarError> {
        if access.is_empty() || refresh.is_empty() {
            return Err(AuthError::SessionMissing.into());
        }
        let now = now_ms() / 1000.0;
        let payload = claims_of(access).ok_or(AuthError::Api {
            status: 400,
            code: Some("invalid_jwt".to_owned()),
        })?;
        let ends = payload.get("exp").filter(|ends| truthy(Some(ends)));
        let left = to_number(ends) - now;
        // One that is no number is never over, as in `auth-js`: the auth server judges the token.
        let Some(ends) = ends.filter(|_| left.is_nan() || left > 0.0) else {
            let mut session = self.renew(refresh).await?;
            return Ok(session["user"].take());
        };
        let user = self.user_of(access).await?;
        let session = value!({
            "access_token": access, "refresh_token": refresh, "user": &user, "token_type": "bearer",
            "expires_in": left, "expires_at": ends,
        });
        self.save(&session);
        Ok(user)
    }

    /// `refreshSession()`
    pub async fn refresh(&mut self) -> Result<(), JarError> {
        let session = self.load().await?.ok_or(AuthError::SessionMissing)?;
        self.renew(text(&session, "refresh_token"))
            .await
            .map(|_| ())
    }

    /// `getUser()`: asks the auth server, so a session ended a moment ago is no session.
    pub async fn user(&mut self) -> Result<Value, JarError> {
        let session = match self.load().await {
            Err(error) => {
                if error == JarError::Auth(AuthError::SessionMissing) {
                    self.remove_session();
                }
                return Err(error);
            }
            Ok(session) => session.unwrap_or_default(),
        };
        match text(&session, "access_token") {
            "" => Err(AuthError::SessionMissing.into()),
            token => self.user_of(token).await,
        }
    }

    async fn user_of(&mut self, token: &str) -> Result<Value, JarError> {
        let answer = self
            .server
            .ask(Method::GET, "/user", Some(token), None)
            .await;
        if answer == Err(AuthError::SessionMissing) {
            self.remove_session();
        }
        let mut answer = answer?;
        match answer.get_mut("user").map(Value::take) {
            _ if answer.is_null() => Err(JarError::Thrown),
            Some(user) if !user.is_null() => Ok(user),
            _ => Ok(answer),
        }
    }

    /// The `sub` of `getClaims()`: checked here, without asking whether the session was ended a moment ago. `Err` only for what
    /// TypeScript throws.
    pub async fn claimed_user(&mut self, cx: &Cx) -> Result<Option<String>, JarError> {
        match self.load().await {
            Ok(Some(_)) => {}
            Err(JarError::Thrown) => return Err(JarError::Thrown),
            Ok(None) | Err(JarError::Auth(_)) => return Ok(None),
        }
        let caller = Caller::new(cx, &self.server.http, &self.request_headers(), None);
        let claims = caller.claims().await;
        let sub = claims.and_then(|claims| claims.sub.clone());
        // Its word that the auth server has ended the session.
        if !caller.take_set_cookies().is_empty() {
            self.remove_session();
        }
        Ok(sub)
    }

    /// `signOut({ scope: 'local' })`: this session alone, and here also when the auth server cannot be asked.
    pub async fn sign_out_here(&mut self) {
        let session = self.load().await.ok().flatten().unwrap_or_default();
        self.remove_session();
        let token = text(&session, "access_token");
        if !token.is_empty() {
            let path = "/logout?scope=local";
            // Whatever it says: here the session is gone.
            let _ = self.server.ask(Method::POST, path, Some(token), None).await;
        }
    }

    // ── The end of a sign-in ──

    /// `finishSignIn`: to `next`, or first to what a new account still has to answer, with the cookies of the session.
    ///
    /// ⚠️ `ensureProfile` stays in Next (decision 44), which makes a missing profile for these cookies. A row that is there is only read:
    /// what the TypeScript brings up to date in it at each sign-in is not done here.
    pub async fn finish(
        mut self,
        cx: &Cx,
        user: &Value,
        origin: &str,
        next: &str,
        visitor: IpAddr,
    ) -> Response {
        let profile = if truthy(Some(user)) {
            Some(std::future::ready(self.onboarding(cx, user, visitor).await))
        } else {
            None
        };
        let answer = finish_sign_in(profile, origin, next).await;
        let mut answer = answer.unwrap_or_else(|_| bare_500());
        self.put_on(&mut answer);
        answer
    }

    async fn onboarding(
        &mut self,
        cx: &Cx,
        user: &Value,
        visitor: IpAddr,
    ) -> Result<OnboardingState, Error> {
        let nobody = || Error::Other("the auth server named no user".to_owned());
        let id = Uuid::try_parse(text(user, "id")).map_err(|_| nobody())?;
        if let Some(state) = onboarding_of(cx, id).await? {
            return Ok(state);
        }
        let none = || Error::Other("Next made no profile".to_owned());
        let headers = self.request_headers();
        let cookies = headers.get(COOKIE).ok_or_else(none)?;
        let reply = cx.bridge.session(cookies, visitor).await;
        self.more.extend(reply.set_cookies);
        if reply.who != Who::SignedIn(id) {
            return Err(none());
        }
        onboarding_of(cx, id).await?.ok_or_else(none)
    }
}

/// `decodeJWT` of `auth-js`, unverified: three parts of base64url, the first two of them JSON.
fn claims_of(token: &str) -> Option<Value> {
    let coded = |part: &&str| {
        let good = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
        part.len() % 4 != 1 && part.bytes().all(good)
    };
    let parts: Vec<&str> = token.split('.').collect();
    let [head, claims, _] = parts[..] else {
        return None;
    };
    let read = |part| json::parse(std::str::from_utf8(&base64::decode_lenient(part)).ok()?).ok();
    read(head).filter(|_| parts.iter().all(coded))?;
    read(claims).filter(|claims| !claims.is_null())
}

async fn onboarding_of(cx: &Cx, id: Uuid) -> Result<Option<OnboardingState>, DbError> {
    let row = sqlx::query_as(r#"SELECT "accountType", phone FROM "Profile" WHERE id = $1"#);
    let row: Option<(Option<String>, Option<String>)> = row.bind(id).fetch_optional(&cx.db).await?;
    Ok(row.map(|(account_type, phone)| OnboardingState {
        account_type,
        phone,
    }))
}

/// `createChunks`. The alphabet of the value is one that `encodeURIComponent` leaves alone.
fn pieces(key: &str, item: &str) -> Vec<(String, String)> {
    let coded = format!("{CODED}{}", base64::encode_url(item.as_bytes()));
    if coded.len() <= PIECE {
        return vec![(key.to_owned(), coded)];
    }
    let pieces = coded.as_bytes().chunks(PIECE).enumerate();
    let pieces =
        pieces.map(|(n, piece)| (format!("{key}.{n}"), String::from_utf8_lossy(piece).into()));
    pieces.collect()
}

/// `isChunkLike`
fn is_piece_of(name: &str, key: &str) -> bool {
    name.strip_prefix(key).is_some_and(|rest| {
        let number = rest.strip_prefix('.');
        let digits = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
        rest.is_empty() || number.is_some_and(|n| n == "0" || digits(n) && !n.starts_with('0'))
    })
}

/// `/^sb-.+-auth-token(?:\.\d+)?$/`
fn is_session(name: &str) -> bool {
    let digits = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    let whole = name.rsplit_once('.').filter(|(_, n)| digits(n));
    let whole = whole.map_or(name, |(whole, _)| whole);
    let middle = whole
        .strip_prefix("sb-")
        .and_then(|rest| rest.strip_suffix("-auth-token"));
    middle.is_some_and(|middle| !middle.is_empty())
}

/// `validatePKCEFlowId`
fn is_flow(id: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
    (8..=64).contains(&id.len()) && id.bytes().all(known)
}

/// A line of these routes for the log, masked. In a test it is kept.
pub(crate) fn say(severity: Severity, message: &str, context: Value) {
    let context = match context {
        Value::Object(context) => context,
        _ => Map::new(),
    };
    #[cfg(test)]
    crate::routes::return_tests::said(severity, message, &context);
    match severity {
        Severity::Info => eno_base::log::log_info(message, context),
        Severity::Warning => eno_base::log::log_warn(message, context),
        Severity::Error => {
            let error = ErrorInfo {
                name: None,
                message: message.to_owned(),
                stack: None,
            };
            eno_base::log::log_error(error, context);
        }
    }
}

/// [`say`] with why something failed beside `context`.
pub(crate) fn say_failed(severity: Severity, message: &str, error: &JarError, context: Value) {
    let mut fields = error.context();
    if let Value::Object(context) = context {
        fields.extend(context);
    }
    say(severity, message, Value::Object(fields));
}
