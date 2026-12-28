//! `src/lib/tiktok-events.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.
//!
//! TikTok Events API: a conversion goes from here to TikTok, after the answer to the visitor. ⛔ Only with a consent answer and a consent
//! record that both cover TikTok, and never an address Apple gave us. ⚠️ TikTok refuses with a 200: only `code` 0 in the body is a yes.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::http::{HeaderMap, header};
use eno_base::{
    apple_signin::is_apple_relay_email, consent_value::server_consent_at, phone::normalize_phone,
};
use eno_fetch::{Bounds, Call, Failure, Fetch};
use js_compat::{
    json,
    text::{to_lower_case, trim, utf16_truncate},
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::{
    cx::{Config, Cx},
    tiktok_consent::consent_covers_tiktok,
};

const ENDPOINT: &str = "https://business-api.tiktok.com/open_api/v1.3/event/track/";

/// TikTok's answer has a few hundred bytes.
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(4), 256 * 1024);

/// What a caller knows about the person.
#[derive(Clone, Default)]
pub struct TikTokIds {
    /// ⛔ Only with `apple_linked`: without that answer it is not sent.
    pub email: Option<String>,
    /// Whether the account has an Apple identity.
    pub apple_linked: Option<bool>,
    pub phone: Option<String>,
    /// Our own id of the account.
    pub external_id: Option<String>,
}

#[derive(Clone, Default)]
pub struct TikTokUser {
    pub email: Option<String>,
    /// ⛔ The email goes out only when this is `Some(false)`.
    pub apple_linked: Option<bool>,
    pub phone: Option<String>,
    pub external_id: Option<String>,
    pub client_ip: Option<String>,
    pub user_agent: Option<String>,
    /// [`tiktok_consent`] of the request. ⛔ Nothing goes out without it.
    pub consent: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TikTokEvent {
    /// ⛔ Only the answer of `consent_record_names_tiktok`: nothing goes out without it.
    pub record_names_tiktok: bool,
    /// Without one the event gets a random id.
    pub event_id: Option<String>,
    pub page_url: Option<String>,
    pub user: Option<TikTokUser>,
    pub properties: Option<Map<String, Value>>,
}

/// Both name a person.
impl fmt::Debug for TikTokIds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TikTokIds")
    }
}

impl fmt::Debug for TikTokUser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TikTokUser")
    }
}

struct Settings<'a> {
    pixel: &'a str,
    token: &'a str,
    test_code: Option<&'a str>,
}

impl<'a> Settings<'a> {
    fn of(config: &'a Config) -> Option<Self> {
        Some(Self {
            pixel: config.get("TIKTOK_PIXEL_ID")?,
            token: config.get("TIKTOK_EVENTS_TOKEN")?,
            test_code: config.get("TIKTOK_TEST_EVENT_CODE"),
        })
    }
}

/// Without both settings every call does nothing.
#[must_use]
pub fn tiktok_events_configured(config: &Config) -> bool {
    Settings::of(config).is_some()
}

/// The half of the question that the request alone answers. ⛔ Not enough: the consent record must say so too.
#[must_use]
pub fn tiktok_consent(h: &HeaderMap, now_ms: i64) -> bool {
    let (flags, ts) = server_consent_at(h, now_ms);
    consent_covers_tiktok(flags.d, ts)
}

/// The visitor's address, browser and consent, with what the caller knows. `client_ip` is `eno_guard`'s; `off-edge` goes to TikTok as it
/// does today.
#[must_use]
pub fn tiktok_user(h: &HeaderMap, client_ip: &str, ids: TikTokIds, now_ms: i64) -> TikTokUser {
    let agent = h.get(header::USER_AGENT).map(|agent| {
        let letters = agent.as_bytes().iter().copied();
        letters.map(char::from).collect::<String>()
    });
    TikTokUser {
        email: ids.email,
        apple_linked: ids.apple_linked,
        phone: ids.phone,
        external_id: ids.external_id,
        client_ip: (client_ip != "anon").then(|| client_ip.to_owned()),
        user_agent: agent.filter(|agent| !agent.is_empty()),
        consent: tiktok_consent(h, now_ms),
    }
}

/// Sends one event, once. Never fails: a number for advertising is not worth an error. Call it from a tracked task, after the answer.
pub async fn send_tiktok_event(cx: &Cx, event: &str, o: TikTokEvent) {
    send_to(ENDPOINT, cx, event, o).await;
}

async fn send_to(endpoint: &str, cx: &Cx, name: &str, o: TikTokEvent) {
    let Some(settings) = Settings::of(&cx.config) else {
        return;
    };
    let Some(user) = o.user.filter(|user| o.record_names_tiktok && user.consent) else {
        return;
    };
    let id = o.event_id.filter(|id| !id.is_empty()).or_else(random_uuid);
    let Some(id) = id else {
        tracing::error!("[tiktok-events] {name} send failed: no random event id");
        return;
    };
    let event = Event {
        name,
        time: since_1970().as_secs(),
        id: &id,
        user: &user,
        page_url: o.page_url.as_deref(),
        properties: o.properties,
    };
    if settings.test_code.is_some() && cx.config.get("NODE_ENV") == Some("production") {
        tracing::error!(
            "[tiktok-events] {name} sent as a TEST event: TIKTOK_TEST_EVENT_CODE is set"
        );
    }
    let body = event.body(&settings);
    match post(&cx.fetch, endpoint, settings.token, &body).await {
        Ok(None) => {}
        Ok(Some((status, text))) => tracing::error!("[tiktok-events] {name} {status} {text}"),
        Err(error) => tracing::error!("[tiktok-events] {name} send failed: {error}"),
    }
}

fn since_1970() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

/// `crypto.randomUUID()`
fn random_uuid() -> Option<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).ok()?;
    let id = uuid::Builder::from_random_bytes(bytes).into_uuid();
    Some(id.to_string())
}

struct Event<'a> {
    name: &'a str,
    /// Seconds.
    time: u64,
    id: &'a str,
    user: &'a TikTokUser,
    page_url: Option<&'a str>,
    properties: Option<Map<String, Value>>,
}

impl Event<'_> {
    fn body(self, settings: &Settings<'_>) -> Value {
        let mut event = Map::new();
        event.insert("event".into(), self.name.into());
        event.insert("event_time".into(), self.time.into());
        event.insert("event_id".into(), self.id.into());
        event.insert("user".into(), user_payload(self.user).into());
        if let Some(url) = self.page_url.filter(|url| !url.is_empty()) {
            event.insert("page".into(), json!({ "url": url }));
        }
        if let Some(properties) = self.properties {
            event.insert("properties".into(), properties.into());
        }
        let mut body = Map::new();
        body.insert("event_source".into(), "web".into());
        body.insert("event_source_id".into(), settings.pixel.into());
        if let Some(code) = settings.test_code {
            body.insert("test_event_code".into(), code.into());
        }
        body.insert("data".into(), json!([event]));
        body.into()
    }
}

fn user_payload(user: &TikTokUser) -> Map<String, Value> {
    // ⛔ Apple's terms: an address from Sign in with Apple may not reach an ad platform. No answer counts as linked.
    let email = user
        .email
        .as_deref()
        .map(|email| to_lower_case(trim(email)))
        .filter(|email| user.apple_linked == Some(false) && !is_apple_relay_email(Some(email)));
    let hashed = [
        ("email", email),
        ("phone", user.phone.as_deref().map(normalize_phone)),
        (
            "external_id",
            user.external_id.as_deref().map(|id| trim(id).to_owned()),
        ),
    ];
    let plain = [("ip", &user.client_ip), ("user_agent", &user.user_agent)];
    let mut payload = Map::new();
    for (key, text) in hashed {
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            payload.insert(key.into(), sha256(&text).into());
        }
    }
    for (key, text) in plain {
        if let Some(text) = text.as_deref().filter(|text| !text.is_empty()) {
            payload.insert(key.into(), text.into());
        }
    }
    payload
}

fn sha256(text: &str) -> String {
    let hash = Sha256::digest(text.as_bytes());
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `None`: TikTok took the event. Otherwise its status and the start of its answer, empty when it broke off.
async fn post(
    fetch: &Fetch,
    endpoint: &str,
    token: &str,
    body: &Value,
) -> Result<Option<(u16, String)>, Failure> {
    let call = Call::post(endpoint)
        .json(body)
        .secret("access-token", token);
    let reply = fetch.send(call, BOUNDS).await?;
    let (ok, status) = (reply.ok(), reply.status());
    let text = reply.first_text().await.unwrap_or_default();
    if ok && taken(&text) {
        return Ok(None);
    }
    Ok(Some((status, utf16_truncate(&text, 300))))
}

/// `JSON.parse(text).code === 0`
fn taken(text: &str) -> bool {
    let answer = json::parse(text).ok();
    let code = answer.as_ref().and_then(|answer| answer.get("code"));
    code.and_then(Value::as_f64) == Some(0.0)
}

#[cfg(test)]
#[path = "tiktok_events_tests.rs"]
mod tests;
