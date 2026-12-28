//! `src/lib/meta-capi.ts`; unit `shared:lib#30`, note `shared-lib-30.md`.
//!
//! Meta Conversions API: conversions go from here to Meta, after the answer to the visitor. ⛔ Only with a consent answer that allows
//! advertising, and never an address Apple gave us.

use std::{
    fmt,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::http::{HeaderMap, HeaderValue};
use eno_base::{
    apple_signin::is_apple_relay_email, attribution::BadEscape, consent_value::server_consent,
};
use eno_fetch::{Bounds, Call, Failure, Fetch};
use js_compat::{
    text::{to_lower_case, trim, trim_start, utf16_truncate},
    url::decode_component,
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::cx::{Config, Cx};

const GRAPH: &str = "https://graph.facebook.com/v21.0";

/// Of Meta's answer only the first 300 characters of a refusal are read.
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(4), 1024);

/// What a caller knows about the person.
#[derive(Clone, Default)]
pub struct MetaIdentifiers {
    /// ⛔ Only with `apple_linked`: without that answer it is not sent.
    pub email: Option<String>,
    pub phone: Option<String>,
    /// Our own id of the profile, user or seller.
    pub external_id: Option<String>,
    /// Whether the account has an Apple identity.
    pub apple_linked: Option<bool>,
}

#[derive(Clone, Default)]
pub struct MetaUserData {
    pub email: Option<String>,
    pub phone: Option<String>,
    pub external_id: Option<String>,
    pub client_ip: Option<String>,
    pub user_agent: Option<String>,
    pub fbp: Option<String>,
    pub fbc: Option<String>,
    /// ⛔ The email goes out only when this is `Some(false)`: the caller asked, and the account is not linked.
    pub apple_linked: Option<bool>,
    /// ⛔ Nothing goes out unless this is `Some(true)`.
    pub ad_consent: Option<bool>,
}

/// Both name a person.
impl fmt::Debug for MetaIdentifiers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MetaIdentifiers")
    }
}

impl fmt::Debug for MetaUserData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MetaUserData")
    }
}

struct Settings<'a> {
    pixel: &'a str,
    token: &'a str,
    test_code: Option<&'a str>,
}

impl<'a> Settings<'a> {
    fn of(config: &'a Config) -> Option<Self> {
        let pixel = config.get("META_PIXEL_ID");
        Some(Self {
            pixel: pixel.or_else(|| config.get("NEXT_PUBLIC_META_PIXEL_ID"))?,
            token: config.get("META_CAPI_TOKEN")?,
            test_code: config.get("META_TEST_EVENT_CODE"),
        })
    }
}

#[must_use]
pub fn meta_capi_configured(config: &Config) -> bool {
    Settings::of(config).is_some()
}

/// The visitor's address, browser, Meta cookies and consent, with what the caller knows. `client_ip` is `eno_guard`'s. The error is TypeScript's `URIError` for a Meta cookie with a broken `%` escape.
pub fn meta_user_data_from_headers(
    h: &HeaderMap,
    client_ip: &str,
    extra: MetaIdentifiers,
) -> Result<MetaUserData, BadEscape> {
    let now_ms = i64::try_from(since_1970().as_millis()).unwrap_or(i64::MAX);
    user_data(h, client_ip, extra, || server_consent(h, now_ms).d)
}

fn user_data(
    h: &HeaderMap,
    client_ip: &str,
    extra: MetaIdentifiers,
    ad_consent: impl FnOnce() -> bool,
) -> Result<MetaUserData, BadEscape> {
    let cookies = joined(h, "cookie", "; ");
    Ok(MetaUserData {
        email: extra.email,
        phone: extra.phone,
        external_id: extra.external_id,
        client_ip: (client_ip != "anon").then(|| client_ip.to_owned()),
        user_agent: Some(joined(h, "user-agent", ", ")).filter(|agent| !agent.is_empty()),
        fbp: cookie(&cookies, "_fbp")?,
        fbc: cookie(&cookies, "_fbc")?,
        apple_linked: extra.apple_linked,
        ad_consent: Some(ad_consent()),
    })
}

/// `headers.get(name) || ''`: several of one name are joined, and each byte is a character.
fn joined(headers: &HeaderMap, name: &str, separator: &str) -> String {
    let text = |value: &HeaderValue| value.as_bytes().iter().map(|&b| char::from(b)).collect();
    let values: Vec<String> = headers.get_all(name).iter().map(text).collect();
    values.join(separator)
}

/// The first cookie of that name with a value: `/(?:^|;\s*)name=([^;]+)/`, decoded.
fn cookie(cookies: &str, name: &str) -> Result<Option<String>, BadEscape> {
    let found = cookies.split(';').enumerate().find_map(|(place, part)| {
        let part = if place == 0 { part } else { trim_start(part) };
        let value = part.strip_prefix(name)?.strip_prefix('=')?;
        (!value.is_empty()).then_some(value)
    });
    found
        .map(|value| decode_component(value).ok_or(BadEscape {}))
        .transpose()
}

fn since_1970() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

/// Sends one event, once. Never fails: a number for advertising is not worth an error. Call it from a tracked task, after the answer.
pub async fn send_meta_capi_event(
    cx: &Cx,
    name: &str,
    event_id: Option<&str>,
    source_url: Option<&str>,
    user: Option<&MetaUserData>,
    custom: Option<Map<String, Value>>,
) {
    send_to(GRAPH, cx, name, event_id, source_url, user, custom).await;
}

async fn send_to(
    graph: &str,
    cx: &Cx,
    name: &str,
    event_id: Option<&str>,
    source_url: Option<&str>,
    user: Option<&MetaUserData>,
    custom: Option<Map<String, Value>>,
) {
    let Some(settings) = Settings::of(&cx.config) else {
        return;
    };
    let Some(user) = user.filter(|user| user.ad_consent == Some(true)) else {
        return;
    };
    let Some(event_id) = event_id
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .or_else(random_uuid)
    else {
        tracing::error!("[meta-capi] {name} no random event id");
        return;
    };
    let event = Event {
        name,
        time: since_1970().as_secs(),
        id: &event_id,
        source_url,
        user,
        custom,
    };
    let body = event.body(settings.test_code);
    if let Err(error) = post(&cx.fetch, graph, &settings, name, &body).await
        && cx.config.get("NODE_ENV") != Some("production")
    {
        tracing::error!("[meta-capi] send failed {error}");
    }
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
    time: u64,
    id: &'a str,
    source_url: Option<&'a str>,
    user: &'a MetaUserData,
    custom: Option<Map<String, Value>>,
}

impl Event<'_> {
    fn body(self, test_code: Option<&str>) -> Value {
        let mut event = Map::new();
        event.insert("event_name".into(), self.name.into());
        event.insert("event_time".into(), self.time.into());
        event.insert("action_source".into(), "website".into());
        event.insert("event_id".into(), self.id.into());
        if let Some(url) = self.source_url.filter(|url| !url.is_empty()) {
            event.insert("event_source_url".into(), url.into());
        }
        event.insert("user_data".into(), user_payload(self.user).into());
        if let Some(custom) = self.custom {
            event.insert("custom_data".into(), custom.into());
        }
        let mut body = json!({ "data": [event] });
        if let Some(code) = test_code {
            body["test_event_code"] = code.into();
        }
        body
    }
}

fn user_payload(user: &MetaUserData) -> Map<String, Value> {
    // ⛔ Apple's terms: an address from Sign in with Apple may not reach an ad platform. No answer counts as linked.
    let email = user
        .email
        .as_deref()
        .filter(|email| user.apple_linked == Some(false) && !is_apple_relay_email(Some(email)));
    let digits = |phone: &str| -> String { phone.chars().filter(char::is_ascii_digit).collect() };
    let lower = |text: &str| to_lower_case(trim(text));
    let hashed = [
        ("em", email.map(lower)),
        ("ph", user.phone.as_deref().map(digits)),
        ("external_id", user.external_id.as_deref().map(lower)),
    ];
    let plain = [
        ("client_ip_address", &user.client_ip),
        ("client_user_agent", &user.user_agent),
        ("fbp", &user.fbp),
        ("fbc", &user.fbc),
    ];
    let mut payload = Map::new();
    for (key, text) in hashed {
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            payload.insert(key.into(), json!([sha256(&text)]));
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

/// ⛔ The address holds the token: it is never logged, and [`Failure`] does not name it.
async fn post(
    fetch: &Fetch,
    graph: &str,
    settings: &Settings<'_>,
    name: &str,
    body: &Value,
) -> Result<(), Failure> {
    let url = format!(
        "{graph}/{}/events?access_token={}",
        settings.pixel, settings.token
    );
    let reply = fetch.send(Call::post(url).json(body), BOUNDS).await?;
    if !reply.ok() {
        let status = reply.status();
        let text = reply.first_text().await.unwrap_or_default();
        tracing::error!("[meta-capi] {name} {status} {}", utf16_truncate(&text, 300));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;

    use eno_bridge::Bridge;
    use eno_db::{Db, DbConfig};
    use eno_fetch::HangUp;
    use serde::Deserialize;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    /// What `oracle/capi.ts` recorded, with the clock at [`NOW_MS`].
    const RECORDED: &str = include_str!("../tests/fixtures/shared-lib-30-capi.json");
    const NOW_MS: i64 = 1_798_250_000_123;

    #[derive(Deserialize)]
    struct Case {
        env: Map<String, Value>,
        on: bool,
        headers: Map<String, Value>,
        ip: String,
        extra: Map<String, Value>,
        opt: Map<String, Value>,
        user: Value,
        asked: Option<Asked>,
    }

    #[derive(Deserialize)]
    struct Asked {
        url: String,
        body: String,
    }

    fn text(map: &Map<String, Value>, key: &str) -> Option<String> {
        map.get(key)?.as_str().map(str::to_owned)
    }

    impl Case {
        fn all() -> Vec<Self> {
            serde_json::from_str(RECORDED).unwrap()
        }

        fn config(&self) -> Config {
            let value = |v: &Value| v.as_str().unwrap().to_owned();
            Config::new(self.env.iter().map(|(name, v)| (name.clone(), value(v))))
        }

        fn headers(&self) -> HeaderMap {
            let header = |(name, value): (&String, &Value)| {
                let name = name.parse::<axum::http::HeaderName>().unwrap();
                // `new Headers()` trims, as does whoever reads a header off the wire.
                (name, value.as_str().unwrap().trim().parse().unwrap())
            };
            self.headers.iter().map(header).collect()
        }

        fn extra(&self) -> MetaIdentifiers {
            MetaIdentifiers {
                email: text(&self.extra, "email"),
                phone: text(&self.extra, "phone"),
                external_id: text(&self.extra, "externalId"),
                apple_linked: self.extra.get("appleLinked").and_then(Value::as_bool),
            }
        }

        /// Its body needs the rule for Apple's relay addresses, which another unit writes.
        fn asks_apple(&self) -> bool {
            let extra = self.extra();
            extra.email.is_some() && extra.apple_linked == Some(false)
        }

        fn check(&self, consent: impl Fn(&HeaderMap) -> bool) {
            let config = self.config();
            assert_eq!(meta_capi_configured(&config), self.on);
            let headers = self.headers();
            let user = user_data(&headers, &self.ip, self.extra(), || consent(&headers));
            let Ok(user) = user else {
                assert_eq!(self.user, "URIError");
                return;
            };
            let expected = self.user.as_object().unwrap();
            for (key, got) in [
                ("email", &user.email),
                ("phone", &user.phone),
                ("externalId", &user.external_id),
                ("clientIp", &user.client_ip),
                ("userAgent", &user.user_agent),
                ("fbp", &user.fbp),
                ("fbc", &user.fbc),
            ] {
                assert_eq!(*got, text(expected, key), "{key} {:?}", self.headers);
            }
            assert_eq!(
                user.ad_consent,
                expected["adConsent"].as_bool(),
                "{:?}",
                self.headers
            );
            let Some(asked) = &self.asked else {
                assert!(!self.on || user.ad_consent != Some(true));
                return;
            };
            let settings = Settings::of(&config).unwrap();
            assert_eq!(
                asked.url,
                format!(
                    "{GRAPH}/{}/events?access_token={}",
                    settings.pixel, settings.token
                )
            );
            let id = text(&self.opt, "eventId").filter(|id| !id.is_empty());
            let url = text(&self.opt, "eventSourceUrl");
            let event = Event {
                name: "Lead",
                time: u64::try_from(NOW_MS / 1000).unwrap(),
                id: id.as_deref().unwrap_or("RANDOM"),
                source_url: url.as_deref(),
                user: &user,
                custom: self
                    .opt
                    .get("customData")
                    .and_then(Value::as_object)
                    .cloned(),
            };
            let body = event.body(settings.test_code);
            assert_eq!(js_compat::json::stringify(&body).unwrap(), asked.body);
        }
    }

    #[test]
    fn the_event_is_the_one_typescript_sends() {
        let mut sent = 0;
        for case in Case::all().iter().filter(|case| !case.asks_apple()) {
            case.check(|headers| server_consent(headers, NOW_MS).d);
            sent += usize::from(case.asked.is_some());
        }
        assert!(sent > 15, "{sent}");
    }

    #[test]
    fn an_address_from_apple_and_a_visitor_without_consent_never_reach_meta() {
        for case in Case::all() {
            case.check(|headers| server_consent(headers, NOW_MS).d);
        }
    }

    #[test]
    fn nothing_prints_a_person() {
        let user = MetaUserData {
            email: Some("a@example.com".into()),
            ..MetaUserData::default()
        };
        assert_eq!(format!("{user:?}"), "MetaUserData");
        assert_eq!(random_uuid().unwrap().len(), 36);
    }

    #[tokio::test]
    async fn one_event_is_one_post() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let graph = format!("http://{}/v21.0", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut asked = String::new();
            while !asked.ends_with(r#"{"a":1}"#) {
                let mut piece = [0; 1024];
                let size = stream.read(&mut piece).await.unwrap();
                asked.push_str(std::str::from_utf8(&piece[..size]).unwrap());
            }
            let answer = "HTTP/1.1 400 Bad Request\r\nContent-Length: 2\r\n\r\nno";
            stream.write_all(answer.as_bytes()).await.unwrap();
            asked
        });
        let settings = Settings {
            pixel: "123",
            token: "tok",
            test_code: None,
        };
        let fetch = Fetch::inside(HangUp::Fails, &[&graph]).unwrap();
        let sent = post(&fetch, &graph, &settings, "Lead", &json!({ "a": 1.0 })).await;
        assert_eq!(sent, Ok(()));
        let asked = server.await.unwrap();
        assert!(asked.starts_with("POST /v21.0/123/events?access_token=tok HTTP/1.1\r\n"));
        assert!(asked.contains("content-type: application/json\r\n"));
    }

    /// Whoever may not be told of is not; the last one, who may, is the only one Meta hears of.
    #[tokio::test]
    async fn only_who_agreed_is_sent() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let graph = format!("http://{}/v21.0", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut asked = String::new();
            while !asked.ends_with("}]}") {
                let mut piece = [0; 1024];
                let size = stream.read(&mut piece).await.unwrap();
                asked.push_str(std::str::from_utf8(&piece[..size]).unwrap());
            }
            let answer = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
            stream.write_all(answer.as_bytes()).await.unwrap();
            asked
        });
        let nowhere = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
        let config = |values: &[(&str, &str)]| {
            let own = |(name, value): &(&str, &str)| ((*name).to_owned(), (*value).to_owned());
            Arc::new(Config::new(values.iter().map(own)))
        };
        let off = Cx {
            db: Db::open(&nowhere).unwrap(),
            fetch: Fetch::inside(HangUp::Fails, &[&graph]).unwrap(),
            bridge: Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
            storage: None,
            config: config(&[("META_PIXEL_ID", "123")]),
        };
        let on = Cx {
            config: config(&[("META_PIXEL_ID", "123"), ("META_CAPI_TOKEN", "tok")]),
            ..off.clone()
        };
        let who = |ad_consent| MetaUserData {
            external_id: Some("u1".into()),
            ad_consent,
            ..MetaUserData::default()
        };
        let (yes, no, unasked) = (who(Some(true)), who(Some(false)), who(None));
        let send = |cx, id, user| send_to(&graph, cx, "Lead", Some(id), None, user, None);
        send(&off, "off", Some(&yes)).await;
        send(&on, "nobody", None).await;
        send(&on, "unasked", Some(&unasked)).await;
        send(&on, "refused", Some(&no)).await;
        send(&on, "", Some(&yes)).await;
        let asked = server.await.unwrap();
        assert!(asked.starts_with("POST /v21.0/123/events?access_token=tok HTTP/1.1\r\n"));
        let (_, body) = asked.split_once("\r\n\r\n").unwrap();
        let body: Value = serde_json::from_str(body).unwrap();
        let event = &body["data"][0];
        assert_eq!(event["event_id"].as_str().unwrap().len(), 36);
        assert_eq!(event["user_data"], Value::Object(user_payload(&yes)));
        // The public one asks Meta's own address, which this client may not reach: it says nothing.
        send_meta_capi_event(&on, "Lead", None, None, Some(&yes), None).await;
    }
}
