//! `src/app/api/consent/route.ts`; unit `area:consent#1`, note `area-consent-1.md`.
//!
//! The record of consent: each choice in the cookie card becomes one row of the audit log (Decree 356/2025, Article 6(2)). A row can never be
//! taken back, so whatever is not surely a choice made on the live site is dropped. It is a beacon that nobody reads the answer of: always an
//! empty 204. The visitor's address is used for the limits only and never saved.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{
    consent_value::{
        CONSENT_V2_KEY, CONSENT_VERSION, StoredConsent, cookie_from_header, is_canonical_eno_host,
        is_consent_expired, is_consent_id, is_native_ua, is_production_eno_host, parse_consent_v2,
    },
    edition::Edition,
    i18n_langs::LANGS,
};
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbError, DbTime, TxOptions};
use eno_guard::{ClientIp, Limit, RateLimiter, exports, read_bytes};
use eno_session::admin::Caller;
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use js_compat::{json, number, text};
use serde_json::{Value, json};

const HOUR: i32 = 3600;
/// One browser that changes its mind. By address and consent id: a mobile network puts many people behind one address.
const PER_BROWSER: Limit = Limit {
    bucket: "consent-record",
    max: 120,
    window_sec: HOUR,
    strict: true,
};
/// One machine that makes up a new consent id for each request.
const PER_ADDRESS: Limit = Limit {
    bucket: "consent-record-ip",
    max: 1000,
    window_sec: HOUR,
    strict: true,
};
const WHOLE_SITE: Limit = Limit {
    bucket: "consent-record-global",
    max: 20_000,
    window_sec: HOUR,
    strict: true,
};

/// In UTF-16 units; a `Content-Length` above it is refused unread.
const MAX_BODY: usize = 2048;
/// A longer body has more than [`MAX_BODY`] units whatever is in it: a unit takes three bytes at most, a byte-order mark three more.
const MAX_BODY_BYTES: usize = 3 * MAX_BODY + 3;
/// In characters: `z.string().max(8)` does not count an emoji twice.
const MAX_LOCALE: usize = 8;
/// Eleven digits.
const MAX_SECONDS: f64 = 99_999_999_999.0;
/// A choice further ahead of the server's clock is marked `clockAhead`, not dropped: the browser already acts on it.
const MAX_CLOCK_SKEW_S: u64 = 300;
/// How long a visitor's record waits for the lock of the log.
const LOCK_TIMEOUT: &str = "1000ms";
const WAIT_FOR_CONNECTION: Duration = Duration::from_secs(1);
const WARN_EVERY_MS: i64 = 60_000;

/// What the route keeps while the server runs.
#[derive(Default)]
struct Own {
    settings: OnceLock<Settings>,
    /// When the last contradiction was written to the log.
    warned_ms: AtomicI64,
}

struct Settings {
    /// `NODE_ENV` is `production`: only a live server writes here.
    live: bool,
    sign_in: Option<SupabaseHttp>,
}

impl Settings {
    fn read(config: &Config) -> Self {
        let sign_in = SupabaseHttp::new(config).unwrap_or_else(|error| {
            tracing::error!(%error, "[consent] no sign-in with these settings: records name no account");
            None
        });
        Self {
            live: config.get("NODE_ENV") == Some("production"),
            sign_in,
        }
    }
}

pub fn routes() -> Router<Cx> {
    let own = Arc::new(Own::default());
    let post =
        async move |State(cx): State<Cx>, Extension(ip): Extension<ClientIp>, request: Request| {
            post(cx, own, ip, request, DbTime::now).await
        };
    Router::new().route("/api/consent", exports().post(post).done())
}

async fn post(
    cx: Cx,
    own: Arc<Own>,
    ip: ClientIp,
    request: Request,
    now: impl FnOnce() -> DbTime,
) -> Response {
    let no_store = [(header::CACHE_CONTROL, "no-store")];
    let mut answer = (StatusCode::NO_CONTENT, no_store).into_response();
    let headers = request.headers().clone();
    // First: before the body is read and before the database, where the limits are too, is asked anything.
    let settings = own.settings.get_or_init(|| Settings::read(&cx.config));
    if !settings.live || !is_production_eno_host(host(&headers)) {
        return answer;
    }
    let Some(choice) = read_choice(request).await else {
        return answer;
    };
    let now_ms = now().millis();
    // The page that sent this is often closing: the record is written even if nobody waits for the answer.
    let db = cx.db.clone();
    let done = db.run_to_end(async move {
        Ok::<_, DbError>(record(&cx, &own, &ip, &headers, &choice, now_ms).await)
    });
    match done.await {
        Ok(cookies) => {
            let cookies = cookies.into_iter().map(|c| (header::SET_COOKIE, c));
            answer.headers_mut().extend(cookies);
        }
        Err(error) => tracing::error!(op = "consent.record", %error, "[consent] not recorded"),
    }
    answer
}

/// The cookies of a session that was refreshed on the way: they belong on the answer.
async fn record(
    cx: &Cx,
    own: &Own,
    ip: &ClientIp,
    headers: &HeaderMap,
    choice: &Choice,
    now_ms: i64,
) -> Vec<HeaderValue> {
    let now_s = now_ms.div_euclid(1000);
    let Some(stored) = stored_choice(choice, headers, now_s) else {
        return Vec::new();
    };
    // Before the limits: a forged record must not use up what the whole site has.
    if choice.contradicts() {
        own.warn(choice, now_ms);
        return Vec::new();
    }
    // One after another: a refused attempt counts too, and must not reach the next counter.
    let ClientIp(ip) = ip;
    let browser = format!("{ip}|{}", choice.cid);
    for (limit, key) in [
        (PER_BROWSER, browser.as_str()),
        (PER_ADDRESS, ip),
        (WHOLE_SITE, "all"),
    ] {
        if !cx.db.check(&limit, key).await.allowed {
            return Vec::new();
        }
    }
    // Only on the bare domain and www: a storefront or teacher page may post here because nothing it sends acts as the visitor.
    let sign_in = own.settings.get().and_then(|s| s.sign_in.as_ref());
    let caller = sign_in
        .filter(|_| is_canonical_eno_host(host(headers)))
        // No sign-in record here: until sign-in moves, only Next writes it.
        .map(|http| Caller::new(cx, http, headers, ip.parse::<IpAddr>().ok()));
    let (profile_id, cookies) = match &caller {
        Some(caller) => {
            let id = caller.profile_id().await.map(str::to_owned);
            (id, caller.take_set_cookies())
        }
        None => (None, Vec::new()),
    };
    let native = headers
        .get(header::USER_AGENT)
        .is_some_and(|agent| is_native_ua(&latin1(agent)));
    let detail = detail(choice, &stored, native, now_s);
    if let Err(error) = append(&cx.db, profile_id, stored.cid, detail).await {
        tracing::error!(op = "consent.record", %error, "[consent] not recorded");
    }
    cookies
}

impl Own {
    fn warn(&self, choice: &Choice, now_ms: i64) {
        let due = |last: i64| (now_ms.saturating_sub(last) > WARN_EVERY_MS).then_some(now_ms);
        let order = Ordering::Relaxed;
        if self.warned_ms.try_update(order, order, due).is_ok() {
            let Choice {
                action, p, a, d, ..
            } = choice;
            // At most 32 plain characters, so safe to write down.
            let copy = &choice.copy;
            tracing::warn!(
                action, p, a, d, %copy,
                "[consent] action contradicts flags — record dropped (throttled, 1/min)"
            );
        }
    }
}

async fn append(
    db: &Db,
    actor: Option<String>,
    subject: String,
    detail: Value,
) -> Result<(), DbError> {
    let options = TxOptions {
        wait: WAIT_FOR_CONNECTION,
        ..TxOptions::default()
    };
    db.transaction_with(options, |tx| {
        Box::pin(async move {
            // First, and for this transaction only.
            sqlx::query("SELECT set_config('lock_timeout', $1, true)")
                .bind(LOCK_TIMEOUT)
                .execute(&mut **tx)
                .await?;
            append_audit(tx, entry(actor.as_deref(), &subject, &detail)).await
        })
    })
    .await
}

/// `tiktok_consent_record` finds the rows by `subject_type`, `subject_id` and `action`.
fn entry<'a>(actor: Option<&'a str>, subject: &'a str, detail: &'a Value) -> AuditInput<'a> {
    AuditInput {
        actor_type: ActorType::User,
        actor_id: actor,
        // On purpose: the log has to prove what was agreed to and when, not where the person was.
        actor_ip: None,
        action: "consent.recorded",
        subject_type: SubjectType::Consent,
        subject_id: subject,
        detail,
        legal_basis: None,
    }
}

/// What the card sent, checked.
#[derive(Clone, Debug, PartialEq)]
struct Choice {
    cid: String,
    p: bool,
    a: bool,
    d: bool,
    copy: String,
    surface: &'static str,
    action: &'static str,
    /// A language of the site, or `other`.
    locale: &'static str,
}

/// The type of the body does not matter: browsers send a beacon with several.
async fn read_choice(request: Request) -> Option<Choice> {
    let length = request.headers().get(header::CONTENT_LENGTH);
    if length.is_some_and(|n| number::from_text(&latin1(n)) > MAX_BODY as f64) {
        return None;
    }
    let body = read_bytes(request, MAX_BODY_BYTES).await.ok()?;
    parse_choice(&body)
}

fn parse_choice(body: &[u8]) -> Option<Choice> {
    let body = body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(body);
    let body = String::from_utf8_lossy(body);
    if text::utf16_len(&body) > MAX_BODY {
        return None;
    }
    let body = json::parse(&body).ok()?;
    let body = body.as_object()?;
    let words = |name: &str| body.get(name)?.as_str();
    let flag = |name: &str| body.get(name)?.as_bool();
    let number = |name: &str| body.get(name)?.as_f64();
    let one_of = |name: &str, all: &[&'static str]| {
        let word = words(name)?;
        all.iter().copied().find(|known| *known == word)
    };
    // The body's own time must be one, but what is recorded is the cookie's.
    let ts = number("ts")?;
    let whole = ts.fract() == 0.0 && ts > 0.0 && ts <= MAX_SECONDS;
    if !whole || number("v")? != CONSENT_VERSION as f64 {
        return None;
    }
    let locale = words("locale").filter(|locale| locale.chars().count() <= MAX_LOCALE)?;
    let known = LANGS.iter().map(|language| language.as_str());
    Some(Choice {
        cid: words("cid").filter(|cid| is_consent_id(cid))?.to_owned(),
        p: flag("p")?,
        a: flag("a")?,
        d: flag("d")?,
        copy: words("copy")
            .filter(|copy| is_copy_version(copy))?
            .to_owned(),
        surface: one_of("surface", &["banner", "settings"])?,
        action: one_of("action", &["allow_all", "decline_all", "save"])?,
        locale: known
            .into_iter()
            .find(|known| *known == locale)
            .unwrap_or("other"),
    })
}

/// `^[\w.-]{1,32}$`
fn is_copy_version(copy: &str) -> bool {
    (1..=32).contains(&copy.len())
        && copy
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

impl Choice {
    /// The card cannot send "Allow all" with a purpose off or "Decline all" with one on.
    fn contradicts(&self) -> bool {
        let flags = [self.p, self.a, self.d];
        match self.action {
            "allow_all" => flags.contains(&false),
            "decline_all" => flags.contains(&true),
            _ => false,
        }
    }
}

/// The consent cookie of the same request, if it says the same. The card writes it before it sends the choice, and it is what the server acts
/// on: a choice without it is no record of anything this browser holds.
fn stored_choice(choice: &Choice, headers: &HeaderMap, now_s: i64) -> Option<StoredConsent> {
    let lines: Vec<String> = headers.get_all(header::COOKIE).iter().map(latin1).collect();
    let cookie = cookie_from_header(Some(&lines.join("; ")), CONSENT_V2_KEY);
    parse_consent_v2(cookie.as_deref()).filter(|stored| {
        !is_consent_expired(stored, now_s)
            && stored.cid == choice.cid
            && (stored.p, stored.a, stored.d) == (choice.p, choice.a, choice.d)
    })
}

/// In the apps analytics and advertising are off whatever is stored, and the record must not claim a yes that never ran.
/// `tiktok_consent` reads `d`, `copyVersion` and `clientTs`.
fn detail(choice: &Choice, stored: &StoredConsent, native: bool, now_s: i64) -> Value {
    let mut detail = json!({
        "p": stored.p,
        "a": stored.a && !native,
        "d": stored.d && !native,
        "version": CONSENT_VERSION,
        "copyVersion": choice.copy,
        "surface": choice.surface,
        "action": choice.action,
        "edition": Edition::Marketplace.as_str(),
        "locale": choice.locale,
        "native": native,
        "clientTs": stored.ts,
    });
    let now_s = u64::try_from(now_s).unwrap_or_default();
    if stored.ts > now_s.saturating_add(MAX_CLOCK_SKEW_S) {
        detail["clockAhead"] = true.into();
    }
    detail
}

fn host(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::HOST)?.to_str().ok()
}

/// One character for each byte, as JavaScript reads a header.
fn latin1(value: &HeaderValue) -> String {
    value.as_bytes().iter().copied().map(char::from).collect()
}

#[cfg(test)]
#[path = "consent_tests.rs"]
mod tests;
