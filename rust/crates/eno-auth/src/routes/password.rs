//! `src/app/api/auth/password/route.ts`.
//!
//! `POST {identifier, password, captchaToken}`: signs in an official partner with a password; everybody else has the other ways. The auth server
//! tells a wrong password from an unknown account, so the browser never asks it itself: here both are one refusal that takes the same time.
//!
//! ⛔ It is the only place that checks the captcha for a password: the auth server does not ask for one from whoever has the secret key. And it looks
//! itself whether the address is confirmed and the account not banned, because that key may pass those checks too.
//!
//! ⛔ It needs `SUPABASE_SECRET_KEY` and `TURNSTILE_SECRET_KEY`. Without either nobody gets in.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{
        HeaderMap, HeaderValue, Method, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE, HOST, RETRY_AFTER},
    },
    response::{IntoResponse, Response},
};
use eno_base::{email_alias::canonical_email, phone::normalize_phone_for_routing};
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{DbTime, sqlx};
use eno_guard::{
    ApiError, BodyFault, JSON_BODY_CAP, Json, Limit, RateLimiter, code, error_text, exports,
    read_json_within,
};
use js_compat::{
    date, json,
    text::{is_space, to_lower_case, trim, utf16_len},
    value::{to_text, truthy},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::handoff_claim::visitor;
use crate::{
    native_auth::to_its_end,
    session_jar::{AuthServer, SessionJar},
    turnstile_verify::{TurnstileCfg, verify_turnstile},
};

/// First: whoever tries many accounts gets no new budget from each of them. Refuses when the database fails.
const PER_ADDRESS: Limit = Limit {
    bucket: "auth-password-ip",
    max: 20,
    window_sec: 900,
    strict: true,
};
/// In UTF-16 units.
const LONGEST_IDENTIFIER: usize = 254;
const LONGEST_PASSWORD: usize = 200;
/// Failures, never attempts: signing in often is no reason to wait. Five within the window end the password's way for the rest of it; the
/// other ways stay open.
const FAILURES_BEFORE_LOCK: f64 = 5.0;
const WINDOW_MS: f64 = 900_000.0;
const KEPT: Duration = Duration::from_secs(960);
/// How long every refusal takes from the look at the partners on: an account that is there costs the auth server more time than one that is not.
const FLOOR: Duration = Duration::from_millis(900);

pub fn routes() -> Router<Cx> {
    routes_with(FLOOR)
}

pub(super) fn routes_with(floor: Duration) -> Router<Cx> {
    let kept = Arc::<OnceLock<Arc<Kit>>>::default();
    let post = async move |State(cx): State<Cx>, request: Request| {
        let kit = Arc::clone(kept.get_or_init(|| Arc::new(Kit::new(&cx.config, floor))));
        let db = cx.db.clone();
        // A failure is counted and a session that was made is kept, whether or not the visitor waits.
        let work = async move { password(&cx, &kit, request).await };
        to_its_end(&db, async move { work.await.into_response() }).await
    };
    Router::new().route("/api/auth/password", exports().post(post).done())
}

/// One for the service.
struct Kit {
    turnstile: TurnstileCfg,
    has_captcha: bool,
    server: Option<AuthServer>,
    grant: Option<Grant>,
    floor: Duration,
}

impl Kit {
    fn new(config: &Config, floor: Duration) -> Self {
        let secret = config.get("TURNSTILE_SECRET_KEY");
        Self {
            turnstile: TurnstileCfg::new(config),
            has_captcha: secret.is_some_and(|secret| !trim(secret).is_empty()),
            server: AuthServer::new(config).ok().flatten(),
            grant: Grant::new(config),
            floor,
        }
    }
}

/// The failures of one account, as both servers keep them. Times in milliseconds.
#[derive(Clone, Copy, Deserialize, Serialize)]
struct Failures {
    #[serde(default)]
    n: f64,
    /// 0 while it is not locked.
    #[serde(default)]
    until: f64,
    #[serde(default, rename = "startedAt")]
    started_at: f64,
}

impl Failures {
    /// Whether it says anything about now. One whose window is over is the past.
    fn counts(&self, now: f64) -> bool {
        !(self.until > 0.0 && self.until <= now) && now - self.started_at <= WINDOW_MS
    }

    /// With one failure more.
    fn after(before: Option<Self>, now: f64) -> Self {
        let started_at = before.map_or(now, |before| before.started_at);
        let n = before.map_or(0.0, |before| before.n) + 1.0;
        let locked = n >= FAILURES_BEFORE_LOCK;
        Self {
            n,
            until: if locked { started_at + WINDOW_MS } else { 0.0 },
            started_at,
        }
    }
}

/// Whose password it is, in the form that the account has.
enum Identifier {
    Email(String),
    Phone(String),
}

impl Identifier {
    /// ⛔ With an `@` it is an address or nothing, never a number: the digits in a bad address would count against whoever has that number.
    fn read(typed: &str) -> Option<Self> {
        if typed.contains('@') {
            let email = to_lower_case(typed);
            return is_email(typed).then(|| Self::Email(canonical_email(&email).to_owned()));
        }
        let digits = normalize_phone_for_routing(typed);
        (!digits.is_empty()).then(|| Self::Phone(format!("+{digits}")))
    }

    fn text(&self) -> &str {
        match self {
            Self::Email(text) | Self::Phone(text) => text,
        }
    }

    const fn name(&self) -> &'static str {
        match self {
            Self::Email(_) => "email",
            Self::Phone(_) => "phone",
        }
    }

    /// An official partner's account. ⛔ To the letter, as both are kept.
    async fn is_partner(&self, cx: &Cx) -> Result<bool, sqlx::Error> {
        let (email, phone) = match self {
            Self::Email(email) => (Some(email), None),
            Self::Phone(phone) => (None, Some(phone)),
        };
        // scripts/rust-login-sign-in.sql: the login sees neither column.
        sqlx::query_scalar("SELECT public.is_partner_account($1, $2)")
            .bind(email)
            .bind(phone)
            .fetch_one(&cx.db)
            .await
    }
}

async fn password(cx: &Cx, kit: &Kit, request: Request) -> Result<Response, ApiError> {
    let headers = request.headers().clone();
    let ip = visitor(&request);
    let body = match read_json_within(request, JSON_BODY_CAP).await {
        Ok(body @ (Value::Object(_) | Value::Array(_))) => body,
        Err(BodyFault::TooLarge) => return Err(ApiError::too_large()),
        // Not one of the shared codes.
        Ok(_) | Err(_) => return Ok(error_text(StatusCode::BAD_REQUEST, "Bad request")),
    };
    let field = |name: &str| {
        let value = body.get(name).filter(|value| truthy(Some(value)));
        value.map_or_else(String::new, |value| to_text(Some(value)))
    };
    let (typed, password) = (field("identifier"), field("password"));
    let typed = trim(&typed);
    let bad = || ApiError::new(code!("invalid_request"), StatusCode::BAD_REQUEST);
    if typed.is_empty()
        || utf16_len(typed) > LONGEST_IDENTIFIER
        || password.is_empty()
        || utf16_len(&password) > LONGEST_PASSWORD
    {
        return Err(bad());
    }
    let too_many = || ApiError::new(code!("rate_limited"), StatusCode::TOO_MANY_REQUESTS);
    if !cx.db.check(&PER_ADDRESS, &ip).await.allowed {
        return Err(too_many());
    }
    let whose = Identifier::read(typed).ok_or_else(bad)?;

    // On what was typed, whether or not there is such an account, so the refusal says nothing about that.
    let key = format!("pwfail:{}", whose.text());
    let failures = cx.db.kv().get::<Failures>(&key).await.map_err(|error| {
        tracing::error!(%error, "[auth/password] lockout backend unavailable — denying");
        too_many()
    })?;
    let now = now_ms();
    let failures = failures.filter(|failures| failures.counts(now));
    if let Some(locked) = failures.filter(|failures| failures.until > now) {
        #[expect(clippy::cast_possible_truncation, reason = "at most the window")]
        let wait = ((locked.until - now) / 1000.0).ceil() as i64;
        let body = Json(json!({ "error": "rate_limited", "retryAfterSec": wait }));
        let headers = [(RETRY_AFTER, HeaderValue::from(wait))];
        return Ok((StatusCode::TOO_MANY_REQUESTS, headers, body).into_response());
    }

    // ⛔ Before the look at the partners: without a token nobody learns who is one. And with a secret that is not set the way is closed, although
    // `verify_turnstile` lets everybody pass then.
    let no_captcha = || ApiError::new(code!("captcha_failed"), StatusCode::FORBIDDEN);
    if !kit.has_captcha {
        tracing::error!(
            "[auth/password] TURNSTILE_SECRET_KEY not configured — refusing password sign-in"
        );
        return Err(no_captcha());
    }
    let token = body.get("captchaToken").filter(|token| truthy(Some(token)));
    let token = token.ok_or_else(no_captcha)?;
    let host = headers.get(HOST).and_then(|host| host.to_str().ok());
    if !verify_turnstile(&kit.turnstile, &cx.fetch, Some(token), Some(&ip), host).await {
        tracing::warn!(
            "[auth/password] captcha rejected — token present but INVALID (secret/sitekey mismatch?)"
        );
        return Err(no_captcha());
    }

    // Not from the start of the request: a visitor who sends the body slowly would have used up the time.
    let floor = Instant::now() + kit.floor;
    match whose.is_partner(cx).await {
        Ok(true) => {}
        // Not counted: no password was looked at, and whoever knows an address could lock its owner out.
        Ok(false) => return Ok(refused_at(floor).await),
        Err(error) => {
            tracing::error!(%error, "[auth/password] partner lookup failed — denying");
            return Ok(refused_at(floor).await);
        }
    }
    let Some(server) = &kit.server else {
        tracing::error!(
            op = "route.unhandled",
            path = "/api/auth/password",
            "no sign-in with these settings"
        );
        return Err(ApiError::internal());
    };
    let Some(grant) = &kit.grant else {
        tracing::error!(
            "[auth/password] SUPABASE_SECRET_KEY or NEXT_PUBLIC_SUPABASE_URL missing — denying"
        );
        return Ok(refused_at(floor).await);
    };
    let mut jar = SessionJar::new(server, &headers);
    let signed_in = match grant.ask(&whose, &password).await {
        Ok((access, refresh)) => match jar.set_session(&access, &refresh).await {
            Ok(_) => Ok(()),
            Err(error) => Err(No::fault(format!("set_session_failed: {error}"))),
        },
        Err(no) => Err(no),
    };
    let mut answer = match signed_in {
        Ok(()) => {
            if let Err(error) = cx.db.kv().delete(&key).await {
                tracing::error!(%error, "[auth/password] could not clear failure record");
            }
            Json(json!({ "ok": true })).into_response()
        }
        Err(no) => {
            let name = whose.name();
            tracing::warn!("[auth/password] sign-in failed — {name} {}", no.why);
            match no.kind {
                // About the request and not the account, so it may be said.
                Kind::Captcha => no_captcha().into_response(),
                // ⛔ An auth server in trouble says nothing about the password: counted, five tries would lock out a right one.
                Kind::Fault => refused_at(floor).await,
                Kind::Refused => {
                    let more = Failures::after(failures, now_ms());
                    match cx.db.kv().set(&key, &more, Some(KEPT)).await {
                        Ok(()) => refused_at(floor).await,
                        // ⛔ What cannot be counted must not go on.
                        Err(error) => {
                            tracing::error!(%error, "[auth/password] could not record failure — denying");
                            too_many().into_response()
                        }
                    }
                }
            }
        }
    };
    jar.put_on(&mut answer);
    Ok(answer)
}

/// ⛔ One refusal for every cause, with no reason in it, at `floor` and not before.
async fn refused_at(floor: Instant) -> Response {
    tokio::time::sleep_until(floor).await;
    ApiError::new(code!("bad_credentials"), StatusCode::UNAUTHORIZED).into_response()
}

#[allow(clippy::cast_precision_loss)] // a time in milliseconds is far below 2^53
fn now_ms() -> f64 {
    DbTime::now().millis() as f64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Captcha,
    /// It says nothing about the account or the password.
    Fault,
    Refused,
}

/// Why there is no session, for the log.
struct No {
    kind: Kind,
    why: String,
}

impl No {
    const fn fault(why: String) -> Self {
        let kind = Kind::Fault;
        Self { kind, why }
    }
}

/// The auth server's password grant, asked with the secret key.
struct Grant {
    http: SupabaseHttp,
    url: String,
    headers: HeaderMap,
}

impl Grant {
    /// None where one of the settings is missing or cannot be used.
    fn new(config: &Config) -> Option<Self> {
        let http = SupabaseHttp::new(config).ok().flatten()?;
        let secret = config.get("SUPABASE_SECRET_KEY")?;
        let base = config.get("NEXT_PUBLIC_SUPABASE_URL")?;
        let bearer = HeaderValue::try_from(format!("Bearer {secret}")).ok()?;
        let json = HeaderValue::from_static("application/json");
        let mut headers = HeaderMap::new();
        headers.insert("apikey", HeaderValue::try_from(secret).ok()?);
        headers.insert(AUTHORIZATION, bearer);
        headers.insert(CONTENT_TYPE, json);
        Some(Self {
            http,
            url: format!("{base}/auth/v1/token?grant_type=password"),
            headers,
        })
    }

    /// The two tokens of a new session.
    async fn ask(&self, whose: &Identifier, password: &str) -> Result<(String, String), No> {
        let body = json!({ whose.name(): whose.text(), "password": password });
        let body = json::stringify(&body).map_err(|error| No::fault(error.to_string()))?;
        let headers = self.headers.clone();
        let asked = self.http.send(Method::POST, &self.url, headers, Some(body));
        let reply = asked
            .await
            .map_err(|failure| No::fault(format!("network: {failure}")))?;
        let (ok, status) = (reply.ok(), reply.status());
        let body = reply.bytes().await.unwrap_or_default();
        // Not JSON is an empty object; an empty answer is null, as Bun reads it.
        let answer = if body.is_empty() {
            Value::Null
        } else {
            json::parse_bytes(&body).unwrap_or_else(|_| json!({}))
        };
        judge(ok, status, &answer, whose)
    }
}

fn judge(
    ok: bool,
    status: u16,
    answer: &Value,
    whose: &Identifier,
) -> Result<(String, String), No> {
    if answer.is_null() {
        return Err(No::fault("network: the answer is null".to_owned()));
    }
    let field = |name: &str| answer.get(name).filter(|value| truthy(Some(value)));
    // ⛔ Both: without the second the session would end within the hour.
    let tokens = field("access_token").zip(field("refresh_token"));
    let Some((access, refresh)) = tokens.filter(|_| ok) else {
        let named = field("error_code").map(|code| to_text(Some(code)));
        let why = named.unwrap_or_else(|| format!("http_{status}"));
        let says = to_lower_case(&to_text(field("msg"))).contains("captcha");
        let kind = if why == "captcha_failed" || says {
            Kind::Captcha
        } else if ok || matches!(status, 401 | 429) || status >= 500 {
            // 401: it refused our key.
            Kind::Fault
        } else {
            Kind::Refused
        };
        return Err(No { kind, why });
    };
    if !is_usable(answer.get("user"), whose, now_ms()) {
        return Err(No {
            kind: Kind::Refused,
            why: "account_not_usable".to_owned(),
        });
    }
    Ok((to_text(Some(access)), to_text(Some(refresh))))
}

/// ⛔ What was typed must itself be confirmed: whoever wrote another person's number or address into an account is not its owner. And no ban.
fn is_usable(user: Option<&Value>, whose: &Identifier, now: f64) -> bool {
    let Some(user) = user.filter(|user| user.is_object() || user.is_array()) else {
        return false;
    };
    let field = |name: &str| user.get(name).filter(|value| truthy(Some(value)));
    let banned = field("banned_until").is_some_and(|until| {
        // A date in a form that is not known here counts as a ban.
        date::parse(&to_text(Some(until))).map_or(true, |until| until > now)
    });
    let confirmed = match whose {
        Identifier::Email(_) => "email_confirmed_at",
        Identifier::Phone(_) => "phone_confirmed_at",
    };
    !banned && field(confirmed).is_some()
}

/// `/^[^\s@]+@[^\s@]+\.[^\s@]+$/`
fn is_email(text: &str) -> bool {
    let Some((name, domain)) = text.split_once('@') else {
        return false;
    };
    let plain = |part: &str| !part.contains(|c| c == '@' || is_space(c));
    // A dot with something before and after it.
    let inner = domain.char_indices().skip(1);
    let dotted = inner
        .filter(|(_, c)| *c == '.')
        .any(|(at, _)| at + 1 < domain.len());
    !name.is_empty() && plain(name) && plain(domain) && dotted
}
