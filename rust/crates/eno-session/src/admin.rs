//! `src/lib/admin.ts`; unit `shared:lib#3`, note `shared-lib-3.md`.
//!
//! Who asks. One [`Caller`] for each request: it verifies the visitor's token, asks the auth server where a decision needs today's answer, and
//! collects the cookies the answer must carry. A session is refreshed by Next alone, over the bridge.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
use axum::http::header::{AUTHORIZATION, COOKIE, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue};
use eno_base::apple_signin::is_apple_linked;
use eno_base::auth_policy::phone_confirmation_trusted;
use eno_base::facebook_signin::is_facebook_linked;
use eno_base::phone::normalize_phone;
use eno_base::trust_math::{BASE, V_PHONE};
use eno_bridge::{SESSION_WAIT, Who};
use eno_core::cx::{Config, Cx, Error};
use eno_core::sign_in_record::{SignInRecord, session_of};
use eno_core::supabase_server_fetch::{AuthError, AuthUser, CookieSession, SupabaseHttp};
use eno_db::{BoxFuture, Db, DbError, DbTime};
use js_compat::{base64, json, text, value};
use serde_json::Value;
use tokio::sync::OnceCell;
use uuid::Uuid;

use crate::supabase_server::{GetUser, SupabaseServer};

/// The whole row, as `getCurrentProfile()` gives it.
#[derive(Clone, PartialEq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct Profile {
    pub id: Uuid,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub avatar_color: String,
    pub phone: Option<String>,
    pub locale: Option<String>,
    pub account_type: Option<String>,
    pub business_name: Option<String>,
    pub trust_score: i32,
    pub trust_tier: String,
    pub positive_interactions: i32,
    pub false_report_strikes: i32,
    pub report_cooldown_until: Option<DbTime>,
    pub enforcement_state: String,
    pub enforcement_until: Option<DbTime>,
    pub good_standing_since: Option<DbTime>,
    pub daily_reminder_opt_in: bool,
    pub availability_skips: i32,
    pub weekly_digest_opt_in: bool,
    /// New accounts have none.
    pub unsubscribe_token: Option<String>,
    pub attr_source: Option<String>,
    pub attr_medium: Option<String>,
    pub attr_campaign: Option<String>,
    pub attr_referrer: Option<String>,
    pub attr_landing_at: Option<DbTime>,
    pub tos_accepted_at: Option<DbTime>,
    pub tos_version: Option<String>,
    pub last_seen_at: Option<DbTime>,
    pub created_at: DbTime,
    pub updated_at: DbTime,
    pub verification_status: String,
    pub verification_tier: Option<String>,
    pub verification_method: Option<String>,
    pub verified_at: Option<DbTime>,
    pub document_expires_at: Option<DbTime>,
    pub compliance_flag: Option<String>,
    pub compliance_flagged_at: Option<DbTime>,
    pub selling_intent_at: Option<DbTime>,
    pub verification_prompt_count: i32,
    pub last_verification_prompt_at: Option<DbTime>,
    pub verification_nudge_opt_out: bool,
}

/// It names a person: not for a log.
impl std::fmt::Debug for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Profile").finish_non_exhaustive()
    }
}

/// Of the row only what an account is shown of itself. The service's login reads it through a function that takes one person.
#[derive(Clone, PartialEq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct Account {
    pub id: Uuid,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub avatar_color: String,
    pub phone: Option<String>,
    pub account_type: Option<String>,
    pub business_name: Option<String>,
    pub trust_score: i32,
    pub trust_tier: String,
    pub availability_skips: i32,
    pub last_seen_at: Option<DbTime>,
}

/// A person and the session they ask with, as the functions of `scripts/rust-login-teachers.sql` want them.
#[derive(Clone, Copy, Debug)]
pub struct Own {
    pub id: Uuid,
    pub session: Option<Uuid>,
}

/// It names a person.
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account").finish_non_exhaustive()
    }
}

/// `ADMIN_EMAILS`, in its order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdminEmails(pub Vec<String>);

impl AdminEmails {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let one = |email: &str| text::to_lower_case(text::trim(email));
        let emails = raw.split(',').map(one);
        Self(emails.filter(|email| !email.is_empty()).collect())
    }

    #[must_use]
    pub fn from_config(config: &Config) -> Self {
        Self::parse(config.get("ADMIN_EMAILS").unwrap_or_default())
    }

    #[must_use]
    pub fn list(&self) -> &[String] {
        &self.0
    }

    /// `isAdminEmail`. Capitals do not matter, spaces around the address do.
    #[must_use]
    pub fn contains(&self, email: Option<&str>) -> bool {
        self.admin(email).is_some()
    }

    /// The address in small letters, if it is an admin's.
    fn admin(&self, email: Option<&str>) -> Option<String> {
        let email = text::to_lower_case(email.filter(|email| !email.is_empty())?);
        self.0.contains(&email).then_some(email)
    }
}

/// The payload of a token that was checked.
#[derive(Clone, PartialEq)]
pub struct Claims {
    pub sub: Option<String>,
    pub email: Option<String>,
    pub raw: Value,
}

/// It names a person.
impl std::fmt::Debug for Claims {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Claims").finish_non_exhaustive()
    }
}

impl Claims {
    fn new(raw: Value) -> Self {
        let text = |name: &str| raw.get(name).and_then(Value::as_str).map(str::to_owned);
        Self {
            sub: text("sub"),
            email: text("email"),
            raw,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct AppleClaims {
    pub id: String,
    pub apple_linked: bool,
    pub email: Option<String>,
}

/// It names a person.
impl std::fmt::Debug for AppleClaims {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppleClaims").finish_non_exhaustive()
    }
}

/// Why there is no profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissingProfile {
    /// Signed out, for sure.
    None,
    /// Nobody could say: the visitor keeps the session and may try again.
    Unavailable,
}

impl MissingProfile {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Unavailable => "unavailable",
        }
    }
}

const SESSION_GONE_CODES: [&str; 6] = [
    "session_not_found",
    "session_expired",
    "bad_jwt",
    "refresh_token_not_found",
    "user_not_found",
    "no_authorization",
];

/// Whether an answer of the auth server is about the session itself. A server that is down says nothing about it.
#[must_use]
pub fn session_refused(e: Option<&AuthError>) -> bool {
    match e {
        None | Some(AuthError::SessionMissing) => true,
        Some(AuthError::Api { status, code }) => {
            matches!(status, 401 | 403)
                || code
                    .as_deref()
                    .is_some_and(|code| SESSION_GONE_CODES.contains(&code))
        }
        Some(_) => false,
    }
}

/// `recordPhoneVerified` of `trust.ts`, which stands in a crate built on this one.
pub trait PhoneCredit: Send + Sync {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>>;
}

const HEARTBEAT_MS: i64 = 5 * 60_000;
const AFTER_ANSWER: Duration = Duration::from_secs(15);
const LEAST_WAIT: Duration = Duration::from_secs(2);
/// Once Next has set cookies the auth server is waited for no longer than this, from the same start: nginx must still pass them on.
const ANSWER_BY: Duration = Duration::from_secs(13);

/// A session with less left is shown to Next within the request: Next refreshes one with less than 90 seconds, and its cookies must reach
/// the browser.
const REFRESH_NEAR_MS: f64 = 150_000.0;
const TELL_AGAIN_MS: i64 = 60_000;
const TOLD_MAX: usize = 20_000;

/// The sessions Next was told of by this process, for the record the law asks for, and when one may be told again: never after an answer,
/// after a minute without one. Telling twice changes nothing, so forgetting is harmless.
static TOLD: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(Mutex::default);

fn told() -> std::sync::MutexGuard<'static, HashMap<String, i64>> {
    TOLD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether this session is to be told now. Of several requests at once one tells.
fn may_tell(session: &str, now: i64) -> bool {
    let mut told = told();
    if told.get(session).is_some_and(|again| now < *again) {
        return false;
    }
    if told.len() >= TOLD_MAX {
        told.clear();
    }
    told.insert(session.to_owned(), now + TELL_AGAIN_MS);
    true
}

/// Next has looked at the session.
fn was_told(session: String) {
    told().insert(session, i64::MAX);
}

/// The sessions Next called over, and until when the last token it was shown lives. A later token is shown to Next again.
static OVER: LazyLock<Mutex<HashMap<String, f64>>> = LazyLock::new(Mutex::default);

fn over() -> std::sync::MutexGuard<'static, HashMap<String, f64>> {
    OVER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The session of a token and the second it ends.
fn life_of(claims: &Value) -> Option<(&str, f64)> {
    Some((
        claims.get("session_id")?.as_str()?,
        claims.get("exp")?.as_f64()?,
    ))
}

fn is_over(claims: &Value) -> bool {
    life_of(claims).is_some_and(|(id, end)| over().get(id).is_some_and(|last| end <= *last))
}

fn note_over(claims: &Value) {
    let Some((id, end)) = life_of(claims) else {
        return;
    };
    let mut over = over();
    if over.len() >= TOLD_MAX {
        // No token lives longer than it says, so these are not needed any more.
        let now = DbTime::now().millis() as f64 / 1000.0;
        over.retain(|_, end| *end > now);
    }
    let last = over.entry(id.to_owned()).or_insert(end);
    *last = last.max(end);
    drop(over);
    told().remove(id);
    note_ended(claims);
}

/// How long a yes of the auth server stands for the other requests of the session, from the moment it was asked.
const ON_FOR: Duration = Duration::from_secs(30);
/// A request waits so long for the one that asks already, and then asks for itself.
const ASKING: Duration = Duration::from_secs(1);

/// What the auth server last said about a session, and when it was asked. A no stays too: a yes that was asked for earlier may come later.
#[derive(Clone, Copy)]
struct Said {
    asked: Instant,
    /// Whose session it is. None: it is over.
    on: Option<Uuid>,
}

static SAID: LazyLock<Mutex<HashMap<Uuid, Said>>> = LazyLock::new(Mutex::default);
/// Of several requests of one session at once one asks. Two sessions may share a place, which costs a moment.
static ASKS: [tokio::sync::Mutex<()>; 64] = [const { tokio::sync::Mutex::const_new(()) }; 64];

fn said() -> std::sync::MutexGuard<'static, HashMap<Uuid, Said>> {
    SAID.lock().unwrap_or_else(PoisonError::into_inner)
}

fn still_on(session: Uuid, person: Uuid, now: Instant) -> bool {
    said()
        .get(&session)
        .is_some_and(|said| said.on == Some(person) && now.duration_since(said.asked) < ON_FOR)
}

fn note_said(session: Uuid, answer: Said) {
    let mut said = said();
    if said.get(&session).is_some_and(|last| {
        last.asked > answer.asked || last.asked == answer.asked && last.on.is_none()
    }) {
        return;
    }
    if said.len() >= TOLD_MAX && !said.contains_key(&session) {
        said.retain(|_, said| answer.asked.duration_since(said.asked) < ON_FOR);
        if said.len() >= TOLD_MAX {
            said.clear();
        }
    }
    said.insert(session, answer);
}

/// This process has heard that the session is over.
fn note_ended(claims: &Value) {
    if let Some(session) = session_id(claims) {
        let asked = Instant::now();
        note_said(session, Said { asked, on: None });
    }
}

fn session_id(claims: &Value) -> Option<Uuid> {
    Uuid::try_parse(claims.get("session_id")?.as_str()?).ok()
}

/// When Next may be asked to note a person's visit again: it writes one down every five minutes.
static VISITS: LazyLock<Mutex<HashMap<Uuid, i64>>> = LazyLock::new(Mutex::default);

fn may_note_visit(person: Uuid, now: i64) -> bool {
    let mut visits = VISITS.lock().unwrap_or_else(PoisonError::into_inner);
    if visits.get(&person).is_some_and(|again| now < *again) {
        return false;
    }
    if visits.len() >= TOLD_MAX {
        visits.retain(|_, again| now < *again);
    }
    visits.insert(person, now + HEARTBEAT_MS);
    true
}

/// One for each request.
pub struct Caller {
    cx: Cx,
    http: SupabaseHttp,
    headers: HeaderMap,
    bearer: Option<String>,
    visitor: Option<IpAddr>,
    record: Option<Arc<SignInRecord>>,
    credit: Option<Arc<dyn PhoneCredit>>,
    asks_each_time: bool,
    /// When the session was first looked at.
    began: OnceLock<Instant>,
    claims: OnceCell<Option<Claims>>,
    /// The session of the cookies, after Next has refreshed it if it had to be. None: nobody could say.
    session: OnceCell<Option<SupabaseServer>>,
    /// The same, when the auth server refused `session` in the last seconds of its life.
    renewed: OnceCell<Option<SupabaseServer>>,
    /// The cookies as the browser has them after this answer: a refresh token is never sent twice.
    cookies: Mutex<HeaderMap>,
    set_cookies: Mutex<Vec<HeaderValue>>,
    /// Next has seen the cookies in this request, and the address of the visitor.
    seen_by_next: AtomicBool,
}

/// It holds a session.
impl std::fmt::Debug for Caller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Caller").finish_non_exhaustive()
    }
}

/// `Authorization: Bearer x`, that spelling only, and `x` as it is.
fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(AUTHORIZATION)?.as_bytes();
    let token = value.strip_prefix(b"Bearer ")?;
    let token: String = token.iter().copied().map(char::from).collect();
    Some(token).filter(|token| !token.is_empty())
}

impl Caller {
    /// `visitor`: the address of the visitor, if it is one.
    #[must_use]
    pub fn new(cx: &Cx, http: &SupabaseHttp, headers: &HeaderMap, visitor: Option<IpAddr>) -> Self {
        Self {
            cx: cx.clone(),
            http: http.clone(),
            headers: headers.clone(),
            bearer: bearer_token(headers),
            visitor,
            record: None,
            credit: None,
            asks_each_time: false,
            began: OnceLock::new(),
            claims: OnceCell::new(),
            session: OnceCell::new(),
            renewed: OnceCell::new(),
            cookies: Mutex::new(headers.clone()),
            set_cookies: Mutex::default(),
            seen_by_next: AtomicBool::new(false),
        }
    }

    /// Each session is written down here, once, as the law asks. Only when sign-in itself has moved: until then Next is told, and writes it.
    #[must_use]
    pub fn with_record(mut self, record: Arc<SignInRecord>) -> Self {
        self.record = Some(record);
        self
    }

    #[must_use]
    pub fn with_credit(mut self, credit: Arc<dyn PhoneCredit>) -> Self {
        self.credit = Some(credit);
        self
    }

    /// For answers with private rows: [`Caller::claims`] also asks the auth server whether the session is still on. Its yes stands for 30
    /// seconds, so one that was ended is refused after that, and at once where this process has heard of the end. TypeScript waits until the
    /// token runs out.
    #[must_use]
    pub const fn asking_each_time(mut self) -> Self {
        self.asks_each_time = true;
        self
    }

    /// The `Set-Cookie` headers collected so far. They go on whatever the route answers, refusals included: a refreshed session that does not
    /// reach the browser is lost.
    pub fn take_set_cookies(&self) -> Vec<HeaderValue> {
        std::mem::take(&mut *self.jar())
    }

    fn jar(&self) -> std::sync::MutexGuard<'_, Vec<HeaderValue>> {
        self.set_cookies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn cookies(&self) -> std::sync::MutexGuard<'_, HeaderMap> {
        self.cookies.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn server(&self, headers: &HeaderMap) -> SupabaseServer {
        SupabaseServer::new(&self.http, headers, DbTime::now().millis())
    }

    /// The session of the cookies. One that has ended goes to Next first: only Next refreshes, and its new cookies then stand for the old.
    async fn cookie_session(&self) -> Option<&SupabaseServer> {
        self.began.get_or_init(Instant::now);
        if let Some(Some(server)) = self.renewed.get() {
            return Some(server);
        }
        let session = self.session.get_or_init(|| async {
            let server = self.server(&self.headers);
            if !matches!(server.session(), CookieSession::Expired(_)) {
                return Some(server);
            }
            self.refreshed().await
        });
        session.await.as_ref()
    }

    fn elapsed(&self) -> Duration {
        self.began.get_or_init(Instant::now).elapsed()
    }

    async fn get_user(&self, server: &SupabaseServer) -> GetUser {
        let passed = self.elapsed();
        if self.jar().is_empty() {
            return server.get_user(None).await;
        }
        let left = ANSWER_BY.saturating_sub(passed).max(LEAST_WAIT);
        let nobody = GetUser::Nobody(AuthError::Retryable { status: 0 });
        let user = tokio::time::timeout(left, server.get_user(None)).await;
        user.unwrap_or(nobody)
    }

    async fn refreshed(&self) -> Option<SupabaseServer> {
        let (who, headers) = self.ask_next().await?;
        (who != Who::Unavailable).then(|| self.server(&headers))
    }

    fn address(&self) -> IpAddr {
        self.visitor.unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
    }

    /// What Next says about the cookies, and the cookies as they are after it.
    async fn ask_next(&self) -> Option<(Who, HeaderMap)> {
        let cookies = one_cookie_header(&self.cookies())?;
        // From the first look at the session, however often it asks. A refresh that could not be waited for is not begun.
        let left = SESSION_WAIT.saturating_sub(self.elapsed());
        if left < LEAST_WAIT {
            return None;
        }
        let ask = self.cx.bridge.session(&cookies, self.address());
        let reply = tokio::time::timeout(left, ask).await.ok()?;
        let headers = after(&cookies, &reply.set_cookies);
        self.cookies().clone_from(&headers);
        self.jar().extend(reply.set_cookies);
        if self.visitor.is_some() && matches!(reply.who, Who::SignedIn(_)) {
            self.seen_by_next.store(true, Ordering::Relaxed);
        }
        Some((reply.who, headers))
    }

    /// `auth.getUser()` for the token of the header, or else for the cookies.
    async fn user(&self, bearer: Option<&str>) -> Result<AuthUser, AuthError> {
        let user = self.asked_user(bearer).await;
        if let Err(error) = &user
            && session_refused(Some(error))
            && let Some(token) = self.token(bearer).await
        {
            note_ended(&token.payload);
        }
        user
    }

    /// The token as it came, checked by nobody here.
    async fn token<'a>(&'a self, bearer: Option<&'a str>) -> Option<Token<'a>> {
        Token::read(match bearer {
            Some(token) => token,
            None => match self.cookie_session().await?.session() {
                CookieSession::Fresh(session) | CookieSession::Expiring(session) => {
                    &session.access_token
                }
                CookieSession::None | CookieSession::Expired(_) => return None,
            },
        })
    }

    async fn asked_user(&self, bearer: Option<&str>) -> Result<AuthUser, AuthError> {
        let nobody = AuthError::Retryable { status: 0 };
        // Without a session there is nothing to forget: a sign-in that has just begun keeps its verifier.
        let empty = |server: &SupabaseServer| matches!(server.session(), CookieSession::None);
        let asked = match bearer {
            Some(token) => self.server(&self.headers).get_user(Some(token)).await,
            None => match self.cookie_session().await {
                Some(server) if empty(server) => return Err(AuthError::SessionMissing),
                Some(server) => self.get_user(server).await,
                None => return Err(nobody),
            },
        };
        let error = match asked {
            GetUser::User(user) => return Ok(*user),
            GetUser::Nobody(error) => error,
            // Refused in the last seconds of its life: Next refreshes it now.
            GetUser::Expired => match self.renewed.get_or_init(|| self.refreshed()).await {
                Some(server) if empty(server) => return Err(AuthError::SessionMissing),
                Some(server) => match self.get_user(server).await {
                    GetUser::User(user) => return Ok(*user),
                    GetUser::Nobody(error) => error,
                    GetUser::Expired => nobody,
                },
                None => nobody,
            },
        };
        if error == AuthError::SessionMissing {
            self.forget_session();
        }
        Err(error)
    }

    /// The auth server has ended the session: the browser must forget it too, whoever asked.
    fn forget_session(&self) {
        let local = ["LOCAL_AUTH", "NEXT_PUBLIC_LOCAL_AUTH"]
            .iter()
            .any(|name| self.cx.config.get(name) == Some("1"));
        let secure = if local { "" } else { "; Secure" };
        let names = session_cookies(&self.cookies(), self.http.cookie_name());
        let mut jar = self.jar();
        for name in names {
            let cookie = format!("{name}=; Path=/; Max-Age=0{secure}; SameSite=lax");
            if let Ok(cookie) = HeaderValue::from_str(&cookie)
                && !jar.contains(&cookie)
            {
                jar.push(cookie);
            }
        }
    }

    async fn admin_of(&self, bearer: Option<&str>) -> Option<String> {
        let user = self.user(bearer).await.ok()?;
        AdminEmails::from_config(&self.cx.config).admin(user.email.as_deref())
    }

    /// `getAdmin()`: the admin's address. Asks the auth server, and only for the cookies: a token in a header opens no admin action.
    pub async fn admin(&self) -> Option<String> {
        self.admin_of(None).await
    }

    /// `getAdminForCount()`: for the numbers of a partner, where the app's token counts too.
    pub async fn admin_for_count(&self) -> Option<String> {
        self.admin_of(self.bearer.as_deref()).await
    }

    /// `createSupabaseServer().auth.getUser()`: whom the auth server knows by the cookies. A token in a header does not count.
    pub async fn session_user(&self) -> Option<AuthUser> {
        self.user(None).await.ok()
    }

    /// `getVerifiedPhone()`: the number the auth server confirmed, as `+84…`.
    pub async fn verified_phone(&self) -> Option<String> {
        let user = self.user(self.bearer.as_deref()).await.ok()?;
        let phone = user.phone.filter(|phone| !phone.is_empty())?;
        phone_confirmation_trusted(user.phone_confirmed_at.as_deref())
            .then(|| normalize_phone(&phone))
    }

    /// `getCurrentProfile()`: the row as it was read. After the answer it notes that the person was here, and the credit for a confirmed phone.
    pub async fn profile(&self) -> Result<Option<Profile>, Error> {
        let Ok(user) = self.user(self.bearer.as_deref()).await else {
            return Ok(None);
        };
        let Some(profile) = profile_of(&self.cx.db, user.id).await? else {
            self.made_by_next(user.id).await?;
            return Ok(profile_of(&self.cx.db, user.id).await?);
        };
        if phone_confirmation_trusted(user.phone_confirmed_at.as_deref())
            && profile.trust_score < BASE + V_PHONE
            && let Some(credit) = self.credit.clone()
        {
            let id = profile.id;
            let limit = AFTER_ANSWER;
            self.cx
                .db
                .spawn_tracked("admin.recordPhoneVerified", limit, async move {
                    if let Err(error) = credit.record_phone_verified(id).await {
                        tracing::error!(op = "admin.recordPhoneVerified", %error, "after an answer");
                    }
                });
        }
        let now = DbTime::now().millis();
        let stale = |seen: DbTime| now - seen.millis() > HEARTBEAT_MS;
        if profile.last_seen_at.is_none_or(stale) {
            let (db, id) = (self.cx.db.clone(), profile.id);
            self.cx
                .db
                .spawn_tracked("presence.heartbeat", AFTER_ANSWER, async move {
                    if let Err(error) = heartbeat(&db, id).await {
                        tracing::error!(op = "presence.heartbeat", %error, "after an answer");
                    }
                });
        }
        Ok(Some(profile))
    }

    /// `getCurrentProfile()` for a route that only reads: of the row what [`Account`] names, and nothing is written here. That the person was
    /// here, and the credit for a phone confirmed later, are written by Next, which is shown the session after the answer.
    pub async fn account(&self) -> Result<Option<Account>, Error> {
        let Ok(user) = self.user(self.bearer.as_deref()).await else {
            return Ok(None);
        };
        let session = self.session_id().await;
        let Some(account) = account_of(&self.cx.db, user.id, session).await? else {
            self.made_by_next(user.id).await?;
            return Ok(account_of(&self.cx.db, user.id, session).await?);
        };
        let now = DbTime::now().millis();
        let seen = account.last_seen_at.map(DbTime::millis);
        let credit = phone_confirmation_trusted(user.phone_confirmed_at.as_deref())
            && account.trust_score < BASE + V_PHONE;
        if credit || seen.is_none_or(|seen| now - seen > HEARTBEAT_MS) {
            self.note_visit(account.id, now).await;
        }
        Ok(Some(account))
    }

    /// The session of the token, for a function of the database that wants it beside the person. ⛔ Only after [`Caller::account`] or
    /// [`Caller::profile_id`] has named that person: the auth server has said yes to this token then, spaces around it or not. Here nobody checks it.
    pub async fn session_id(&self) -> Option<Uuid> {
        let token = self.token(self.bearer.as_deref().map(str::trim)).await;
        token.and_then(|token| session_id(&token.payload))
    }

    async fn note_visit(&self, person: Uuid, now: i64) {
        // Next has looked within this request, and noted it.
        if self.seen_by_next.load(Ordering::Relaxed) {
            return;
        }
        let Some(visitor) = self.visitor else {
            return;
        };
        let bridge = self.cx.bridge.clone();
        let show: BoxFuture<'static, Who> = if self.bearer.is_some() {
            let Some(token) = self.headers.get(AUTHORIZATION).cloned() else {
                return;
            };
            Box::pin(async move { bridge.session_of_token(&token, visitor).await.who })
        } else {
            // Next would refresh it, and the new cookies could not reach the browser: a later request notes the visit.
            if self.refresh_is_near(now).await {
                return;
            }
            let Some(cookies) = one_cookie_header(&self.cookies()) else {
                return;
            };
            Box::pin(async move { bridge.session(&cookies, visitor).await.who })
        };
        if may_note_visit(person, now) {
            let db = &self.cx.db;
            db.spawn_tracked("admin.noteVisit", AFTER_ANSWER, async move {
                show.await;
            });
        }
    }

    /// `ensureProfile`, which stays in Next until sign-in moves: asked about a session or the app's token, Next makes the row that is missing.
    async fn made_by_next(&self, id: Uuid) -> Result<(), Error> {
        let who = match self.headers.get(AUTHORIZATION) {
            Some(token) if self.bearer.is_some() => {
                let reply = self.cx.bridge.session_of_token(token, self.address()).await;
                Some(reply.who)
            }
            _ => self.ask_next().await.map(|(who, _)| who),
        };
        match who {
            Some(Who::SignedIn(made)) if made == id => Ok(()),
            _ => Err(Error::Other("Next made no profile".to_owned())),
        }
    }

    /// `missingProfileReason()`: asks once more, so that a server that was down for a moment signs nobody out.
    pub async fn missing_profile_reason(&self) -> MissingProfile {
        match self.user(self.bearer.as_deref()).await {
            Err(error) if session_refused(Some(&error)) => MissingProfile::None,
            _ => MissingProfile::Unavailable,
        }
    }

    /// `getCurrentClaims()`: what the token says, checked here and once for the request. It may show or count something; a session ended a
    /// moment ago still passes, so it opens nothing. One that Next has called over passes no more.
    pub async fn claims(&self) -> Option<&Claims> {
        let claims = self.claims.get_or_init(|| async {
            let claims = Claims::new(self.verified().await?);
            if is_over(&claims.raw) || self.asks_each_time && !self.is_on(&claims).await {
                return None;
            }
            match &self.record {
                Some(record) => record.note_session(&claims.raw, self.visitor),
                None if self.tell_next(&claims.raw).await => {}
                None => return None,
            }
            Some(claims)
        });
        claims.await.as_ref()
    }

    /// Whether the auth server still knows the session of this token. When it cannot be asked the token counts, as in TypeScript.
    async fn is_on(&self, claims: &Claims) -> bool {
        let sub = claims.sub.as_deref();
        let Some(person) = sub.and_then(|sub| Uuid::try_parse(sub).ok()) else {
            return false;
        };
        let session = session_id(&claims.raw);
        let known = || session.is_some_and(|id| still_on(id, person, Instant::now()));
        if known() {
            return true;
        }
        let place = session.and_then(|id| ASKS.get(usize::from(id.as_bytes()[15]) % ASKS.len()));
        let _asks = match place {
            Some(place) => tokio::time::timeout(ASKING, place.lock()).await.ok(),
            None => None,
        };
        if known() {
            return true;
        }
        let asked = Instant::now();
        match self.user(self.bearer.as_deref()).await {
            Ok(user) if user.id == person => {
                if let Some(session) = session {
                    let on = Some(person);
                    note_said(session, Said { asked, on });
                }
                true
            }
            Ok(_) => false,
            Err(error) => !session_refused(Some(&error)),
        }
    }

    /// `noteSession()`, which stays in Next until sign-in moves: a session this process has not seen is shown to Next, once. After the answer
    /// where that is safe. It fails no request. False: Next, asked to refresh a session that is about to end, says that it is over.
    async fn tell_next(&self, claims: &Value) -> bool {
        let now = DbTime::now();
        // Without an address there is nothing to write down: the next request may have one.
        let (Some(session), Some(visitor)) = (session_of(claims, now), self.visitor) else {
            return true;
        };
        let session = session.session_id;
        if !may_tell(&session, now.millis()) {
            return true;
        }
        let bridge = self.cx.bridge.clone();
        let tell: BoxFuture<'static, Who> = if self.bearer.is_some() {
            let Some(token) = self.headers.get(AUTHORIZATION).cloned() else {
                return true;
            };
            Box::pin(async move { bridge.session_of_token(&token, visitor).await.who })
        } else if self.seen_by_next.load(Ordering::Relaxed) {
            was_told(session);
            return true;
        } else if self.refresh_is_near(now.millis()).await {
            return match self.ask_next().await {
                Some((Who::SignedIn(_), _)) => {
                    was_told(session);
                    true
                }
                Some((Who::SignedOut, _)) => {
                    note_over(claims);
                    false
                }
                Some((Who::Unavailable, _)) | None => true,
            };
        } else {
            let Some(cookies) = one_cookie_header(&self.cookies()) else {
                return true;
            };
            Box::pin(async move { bridge.session(&cookies, visitor).await.who })
        };
        let shown = claims.clone();
        let work = async move {
            match tell.await {
                Who::SignedIn(_) => was_told(session),
                Who::SignedOut => note_over(&shown),
                Who::Unavailable => {}
            }
        };
        let db = &self.cx.db;
        db.spawn_tracked("admin.noteSession", AFTER_ANSWER, work);
        true
    }

    async fn refresh_is_near(&self, now: i64) -> bool {
        match self.cookie_session().await.map(SupabaseServer::session) {
            Some(session @ CookieSession::Fresh(_)) => ends_soon(session, now),
            _ => true,
        }
    }

    /// Whether this request may have the session of its cookies refreshed. Asks nobody. ⛔ A route that hands requests on to Next asks this
    /// first and hands such a one on: the new cookies would not go with it, and Next would refresh with a token that is used up.
    #[must_use]
    pub fn needs_a_refresh(&self) -> bool {
        let now = DbTime::now().millis();
        let server = self.server(&self.headers);
        !matches!(server.session(), CookieSession::None) && ends_soon(server.session(), now)
    }

    async fn verified(&self) -> Option<Value> {
        let token = self.token(self.bearer.as_deref()).await?;
        if !token.lives(DbTime::now().millis()) {
            return None;
        }
        // Everything but the one kind of key in use is the auth server's to judge.
        let key = match token.kid() {
            Some(kid) => self.http.jwk(kid).await.ok()?,
            None => None,
        };
        match key.as_ref().and_then(p256_point) {
            Some(point) => token.signed_by(&point).then_some(token.payload),
            None => {
                let user = self.http.get_user(token.whole).await;
                if user == Err(AuthError::SessionMissing) {
                    note_ended(&token.payload);
                    self.forget_session();
                }
                user.is_ok().then_some(token.payload)
            }
        }
    }

    /// `getCurrentProfileId()`. An empty text stays one.
    pub async fn profile_id(&self) -> Option<&str> {
        self.claims().await?.sub.as_deref()
    }

    /// The session that the claims name, for a function of the database that looks it up again.
    pub async fn session(&self) -> Option<Uuid> {
        session_id(&self.claims().await?.raw)
    }

    /// `isCurrentUserAdminByClaims()`: may change a number on a page, never open a door.
    pub async fn admin_by_claims(&self) -> bool {
        let email = self
            .claims()
            .await
            .and_then(|claims| claims.email.as_deref());
        AdminEmails::from_config(&self.cx.config).contains(email)
    }

    /// Without claims yes: nobody is offered to link what may be linked.
    pub async fn apple_linked(&self) -> bool {
        let claims = self.claims().await;
        claims.is_none_or(|claims| is_apple_linked(claims.raw.get("app_metadata")))
    }

    /// As [`Caller::apple_linked`].
    pub async fn facebook_linked(&self) -> bool {
        let claims = self.claims().await;
        claims.is_none_or(|claims| is_facebook_linked(claims.raw.get("app_metadata")))
    }

    /// `currentAppleClaims()`
    pub async fn apple_claims(&self) -> Option<AppleClaims> {
        let claims = self.claims().await?;
        Some(AppleClaims {
            id: claims.sub.clone().filter(|sub| !sub.is_empty())?,
            apple_linked: is_apple_linked(claims.raw.get("app_metadata")),
            email: claims.email.clone(),
        })
    }
}

async fn profile_of(db: &Db, id: Uuid) -> Result<Option<Profile>, DbError> {
    // Columns of the site's own database: a new one that this struct does not name is left out.
    Ok(sqlx::query_as(
        r#"SELECT id, email, "displayName", "avatarUrl", "avatarColor", phone, locale, "accountType", "businessName", "trustScore", "trustTier",
               "positiveInteractions", "falseReportStrikes", "reportCooldownUntil", "enforcementState", "enforcementUntil", "goodStandingSince",
               "dailyReminderOptIn", "availabilitySkips", "weeklyDigestOptIn", "unsubscribeToken", "attrSource", "attrMedium", "attrCampaign",
               "attrReferrer", "attrLandingAt", "tosAcceptedAt", "tosVersion", "lastSeenAt", "createdAt", "updatedAt", "verificationStatus",
               "verificationTier", "verificationMethod", "verifiedAt", "documentExpiresAt", "complianceFlag", "complianceFlaggedAt",
               "sellingIntentAt", "verificationPromptCount", "lastVerificationPromptAt", "verificationNudgeOptOut"
             FROM "Profile" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?)
}

async fn account_of(db: &Db, id: Uuid, session: Option<Uuid>) -> Result<Option<Account>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT id, email, "displayName", "avatarUrl", "avatarColor", phone, "accountType", "businessName", "trustScore", "trustTier",
               "availabilitySkips", "lastSeenAt" FROM public.own_account($1, $2)"#,
    )
    .bind(id)
    .bind(session)
    .fetch_optional(db)
    .await?)
}

/// The condition stands in the write too: of two requests at once one writes.
async fn heartbeat(db: &Db, id: Uuid) -> Result<(), DbError> {
    let now = DbTime::now();
    sqlx::query(
        r#"UPDATE "Profile" SET "lastSeenAt" = $2, "updatedAt" = $2 WHERE id = $1 AND ("lastSeenAt" IS NULL OR "lastSeenAt" < $3)"#,
    )
    .bind(id)
    .bind(now)
    .bind(DbTime::from_millis(now.millis() - HEARTBEAT_MS))
    .execute(db.one_write())
    .await?;
    Ok(())
}

/// Every `Cookie` line as one.
fn one_cookie_header(headers: &HeaderMap) -> Option<HeaderValue> {
    let lines: Vec<&[u8]> = headers
        .get_all(COOKIE)
        .iter()
        .map(HeaderValue::as_bytes)
        .collect();
    if lines.is_empty() {
        return None;
    }
    HeaderValue::from_bytes(&lines.join(&b"; "[..])).ok()
}

/// The visitor's cookies once the browser has taken `set`. Next writes values so that they can be sent back as they are.
fn after(cookies: &HeaderValue, set: &[HeaderValue]) -> HeaderMap {
    let mut lines: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let mut put = |pair: &[u8]| {
        let at = pair.iter().position(|b| *b == b'=').unwrap_or(pair.len());
        let (name, value) = (pair[..at].trim_ascii(), pair.get(at..).unwrap_or_default());
        lines.retain(|(known, _)| known != name);
        lines.push((name.to_vec(), value.to_vec()));
    };
    cookies
        .as_bytes()
        .split(|b| *b == b';')
        .filter(|pair| !pair.trim_ascii().is_empty())
        .for_each(&mut put);
    set.iter()
        .filter_map(|line| line.as_bytes().split(|b| *b == b';').next())
        .for_each(put);
    let pairs: Vec<Vec<u8>> = lines
        .into_iter()
        .filter(|(_, value)| value != b"=")
        .map(|(name, value)| [name, value].concat())
        .collect();
    let mut headers = HeaderMap::new();
    if let Ok(line) = HeaderValue::from_bytes(&pairs.join(&b"; "[..])) {
        headers.insert(COOKIE, line);
    }
    headers
}

/// The cookies `auth-js` keeps a session in, whole or in numbered pieces, and the one of a sign-in that was started.
fn session_cookies(headers: &HeaderMap, name: &str) -> Vec<String> {
    let line = one_cookie_header(headers);
    // Another cookie may hold bytes that are no ASCII. The names looked for are.
    let line = line.as_ref();
    let line = line.map(|line| String::from_utf8_lossy(line.as_bytes()));
    let names = line.as_deref().unwrap_or_default().split(';');
    let names = names.filter_map(|pair| pair.trim_start().split('=').next());
    let belongs = |found: &&str| {
        [name.to_owned(), format!("{name}-code-verifier")]
            .iter()
            .any(|key| {
                found.strip_prefix(key.as_str()).is_some_and(|rest| {
                    rest.is_empty() || rest.strip_prefix('.').is_some_and(is_piece_number)
                })
            })
    };
    names.filter(belongs).map(str::to_owned).collect()
}

fn is_piece_number(text: &str) -> bool {
    text == "0"
        || !text.is_empty() && !text.starts_with('0') && text.bytes().all(|b| b.is_ascii_digit())
}

struct Token<'a> {
    whole: &'a str,
    header: Value,
    payload: Value,
    signature: Vec<u8>,
    /// What was signed: the first two parts with their dot.
    signed: &'a str,
}

impl<'a> Token<'a> {
    fn read(whole: &'a str) -> Option<Self> {
        let parts: Vec<&str> = whole.split('.').collect();
        let [header, payload, signature] = parts.as_slice() else {
            return None;
        };
        let coded = |part: &&str| {
            let known = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
            part.len() % 4 != 1 && part.bytes().all(known)
        };
        if !parts.iter().all(coded) {
            return None;
        }
        let value = |part: &str| {
            let bytes = base64::decode_lenient(part);
            json::parse(std::str::from_utf8(&bytes).ok()?).ok()
        };
        Some(Self {
            whole,
            header: value(header)?,
            payload: value(payload).filter(Value::is_object)?,
            signature: base64::decode_lenient(signature),
            signed: whole.rsplit_once('.')?.0,
        })
    }

    /// To the second, without a margin. A token that names no end is refused.
    fn lives(&self, now_ms: i64) -> bool {
        let end = self.payload.get("exp");
        value::truthy(end) && value::to_number(end) > now_ms.div_euclid(1000) as f64
    }

    /// The name of its key, if it is signed the one way this checks by itself.
    fn kid(&self) -> Option<&str> {
        (self.header.get("alg")?.as_str()? == "ES256")
            .then_some(self.header.get("kid")?.as_str()?)
            .filter(|kid| !kid.is_empty())
    }

    fn signed_by(&self, point: &[u8]) -> bool {
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, point)
            .verify(self.signed.as_bytes(), &self.signature)
            .is_ok()
    }
}

/// The public point of a P-256 key. None for a key of another kind.
fn p256_point(jwk: &Value) -> Option<Vec<u8>> {
    if jwk.get("kty")? != "EC" || jwk.get("crv")? != "P-256" {
        return None;
    }
    let half = |name: &str| {
        let bytes = base64::decode_lenient(jwk.get(name)?.as_str()?);
        (bytes.len() == 32).then_some(bytes)
    };
    Some([vec![4], half("x")?, half("y")?].concat())
}

fn ends_soon(session: &CookieSession, now: i64) -> bool {
    match session {
        CookieSession::Fresh(session) => session
            .expires_at
            .is_some_and(|at| at * 1000.0 - (now as f64) < REFRESH_NEAR_MS),
        _ => true,
    }
}

/// Puts the collected cookies on an answer.
pub fn put_set_cookies(caller: &Caller, headers: &mut HeaderMap) {
    for cookie in caller.take_set_cookies() {
        headers.append(SET_COOKIE, cookie);
    }
}

#[cfg(test)]
#[path = "admin_tests.rs"]
mod tests;
