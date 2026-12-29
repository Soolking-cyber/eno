//! `src/lib/push.ts`; unit `shared:lib#43`, note `shared-lib-43.md`.
//!
//! A notice to the browsers and the apps of one person. The writing for the browsers' push services is RFC 8291 (the secret text) and RFC
//! 8292 (who sends it), as the package `web-push` does it.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Once;
use std::time::Duration;

use aws_lc_rs::aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::agreement::{ECDH_P256, PrivateKey, UnparsedPublicKey, agree};
use aws_lc_rs::rand::{self, SystemRandom};
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Config, Cx};
use eno_db::{DbError, DbTime, sqlx};
use eno_fetch::{Bounds, Call, Redirects};
use futures_util::{StreamExt, stream};
use hkdf::Hkdf;
use js_compat::{base64, text::utf16_truncate};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::Sha256;
use url::Url;
use uuid::Uuid;

use crate::native_push::send_native_push_to_profile;
use crate::unread::badge_count_for;

/// What a device gets.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PushPayload {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub badge: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub silent: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ring: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PushText {
    Plain(String),
    Pair { vi: String, en: String },
}

/// What the caller says: a [`PushPayload`] whose texts may be in two languages.
#[derive(Clone, Debug, PartialEq)]
pub struct PushInput {
    pub title: PushText,
    pub body: Option<PushText>,
    pub url: Option<String>,
    pub tag: Option<String>,
    pub badge: Option<i64>,
    pub silent: Option<bool>,
    pub ring: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    VeryLow,
    Low,
    Normal,
    High,
}

impl Urgency {
    const fn as_str(self) -> &'static str {
        match self {
            Self::VeryLow => "very-low",
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
        }
    }
}

/// Set to `true` where every push leaves from Next (`eno_bridge`): then this service holds no key of a push service and reads no address of a
/// device. The server sets it itself; it is no setting of the machine.
pub const BY_NEXT: &str = "ENO_RS_PUSH_BY_NEXT";

/// Whether [`BY_NEXT`] is set.
#[must_use]
pub fn by_next(config: &Config) -> bool {
    config.get(BY_NEXT) == Some("true")
}

/// How the push services treat it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PushDelivery {
    pub urgency: Option<Urgency>,
    /// None: four weeks.
    pub ttl_sec: Option<u32>,
    /// A newer one of the same topic takes the place of one that still waits.
    pub topic: Option<String>,
    /// The number on the icon stays as it is.
    pub skip_badge: bool,
}

/// The stored language of the receiver decides; for somebody without one both stand in the text.
fn in_language(input: PushInput, locale: Option<&str>) -> PushPayload {
    let locale = locale.filter(|locale| !locale.is_empty());
    let pick = |text: PushText| match (text, locale) {
        (PushText::Plain(text), _) => text,
        (PushText::Pair { vi, en }, None) => format!("{vi} · {en}"),
        (PushText::Pair { vi, .. }, Some("vi")) => vi,
        (PushText::Pair { en, .. }, Some(_)) => en,
    };
    PushPayload {
        title: pick(input.title),
        body: input.body.map(pick),
        url: input.url,
        tag: input.tag,
        badge: input.badge,
        silent: input.silent,
        ring: input.ring,
    }
}

/// In UTF-16 units. Next refuses more, and no device shows as much.
const MOST_TITLE: usize = 200;
const MOST_BODY: usize = 500;

/// `PushInput` of `src/lib/push.ts`.
fn as_said(input: &PushInput) -> Value {
    let text = |text: &PushText, most: usize| match text {
        PushText::Plain(text) => json!(utf16_truncate(text, most)),
        PushText::Pair { vi, en } => {
            json!({ "vi": utf16_truncate(vi, most), "en": utf16_truncate(en, most) })
        }
    };
    let fields = [
        ("title", Some(text(&input.title, MOST_TITLE))),
        (
            "body",
            input.body.as_ref().map(|body| text(body, MOST_BODY)),
        ),
        ("url", input.url.as_ref().map(|url| json!(url))),
        ("tag", input.tag.as_ref().map(|tag| json!(tag))),
        ("badge", input.badge.map(|badge| json!(badge))),
        ("silent", input.silent.map(|silent| json!(silent))),
        ("ring", input.ring.map(|ring| json!(ring))),
    ];
    let fields = fields.into_iter();
    let said = fields.filter_map(|(name, value)| Some((name.to_owned(), value?)));
    Value::Object(said.collect())
}

/// `PushDelivery` of `src/lib/push.ts`.
fn as_ordered(delivery: &PushDelivery) -> Value {
    let mut said = Map::new();
    if let Some(urgency) = delivery.urgency {
        said.insert("urgency".to_owned(), json!(urgency.as_str()));
    }
    if let Some(ttl) = delivery.ttl_sec {
        said.insert("ttlSec".to_owned(), json!(ttl));
    }
    if let Some(topic) = &delivery.topic {
        said.insert("topic".to_owned(), json!(topic));
    }
    if delivery.skip_badge {
        said.insert("skipBadge".to_owned(), json!(true));
    }
    Value::Object(said)
}

async fn payload_for(ctx: &Cx, id: Uuid, input: PushInput) -> PushPayload {
    let pair = |text: &PushText| matches!(text, PushText::Pair { .. });
    if !pair(&input.title) && !input.body.as_ref().is_some_and(pair) {
        return in_language(input, None);
    }
    let locale: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT locale FROM "Profile" WHERE id = $1"#)
            .bind(id)
            .fetch_optional(&ctx.db)
            .await
            .unwrap_or_default();
    in_language(input, locale.flatten().as_deref())
}

/// One call to Google or Apple alone may take 30 seconds.
const NATIVE: Duration = Duration::from_secs(60);
const SERVICE: Bounds = Bounds::new(Duration::from_secs(30), 64 * 1024);
const AT_ONCE: usize = 4;

/// To every device of the person; answers how many browsers' services took it. An address the service no longer knows is deleted. Without
/// keys for the browsers only the apps are asked, and nobody waits here for the apps' services. With [`BY_NEXT`] Next does all of it and this
/// answers 0: call it once, after the commit.
///
/// # Errors
/// The database. A browser that cannot be reached is none.
pub async fn send_push_to_profile(
    ctx: &Cx,
    id: Uuid,
    input: PushInput,
    d: &PushDelivery,
) -> Result<u32, DbError> {
    if by_next(&ctx.config) {
        let handed = ctx.bridge.push(id, as_said(&input), as_ordered(d)).await;
        if let Err(error) = handed {
            tracing::error!(%error, "[push] Next did not take a push");
        }
        return Ok(0);
    }
    let mut payload = payload_for(ctx, id, input).await;
    let (cx, native) = (ctx.clone(), json!(payload));
    ctx.db
        .spawn_tracked("push.sendNativePushToProfile", NATIVE, async move {
            let sent = send_native_push_to_profile(&cx, &id.to_string(), &native).await;
            if let Err(error) = sent {
                let info = ErrorInfo {
                    name: Some("Error".to_owned()),
                    message: error.to_string(),
                    stack: None,
                };
                let op = json!("push.sendNativePushToProfile");
                log_error(info, Map::from_iter([("op".to_owned(), op)]));
            }
        });
    let Some(sender) = Sender::from_config(&ctx.config) else {
        return Ok(0);
    };
    let subscriptions: Vec<(String, String, String)> = sqlx::query_as(
        r#"SELECT endpoint, p256dh, auth FROM "PushSubscription" WHERE "profileId" = $1 ORDER BY id"#,
    )
    .bind(id)
    .fetch_all(&ctx.db)
    .await?;
    if subscriptions.is_empty() {
        return Ok(0);
    }
    if payload.badge.is_none() && !d.skip_badge {
        payload.badge = badge_count_for(ctx, id).await;
    }
    let body = json!(payload).to_string();
    let (body, sender) = (body.as_str(), &sender);
    let sends = subscriptions
        .into_iter()
        .map(|(endpoint, key, auth)| async move {
            let end = match sender.call(&endpoint, &key, &auth, body, d) {
                Some(call) => match ctx.fetch.send(call, SERVICE).await {
                    Ok(reply) if reply.ok() => End::Taken,
                    Ok(reply) if matches!(reply.status(), 404 | 410) => End::Gone,
                    _ => End::Failed,
                },
                None => End::Failed,
            };
            (endpoint, end)
        });
    let ends: Vec<(String, End)> = stream::iter(sends)
        .buffer_unordered(AT_ONCE)
        .collect()
        .await;
    let sent = ends.iter().filter(|(_, end)| *end == End::Taken).count();
    let gone: Vec<String> = ends
        .into_iter()
        .filter(|(_, end)| *end == End::Gone)
        .map(|(endpoint, _)| endpoint)
        .collect();
    if !gone.is_empty() {
        sqlx::query(
            r#"DELETE FROM "PushSubscription" WHERE "profileId" = $1 AND endpoint = ANY($2)"#,
        )
        .bind(id)
        .bind(gone)
        .execute(ctx.db.one_write())
        .await?;
    }
    Ok(u32::try_from(sent).unwrap_or(u32::MAX))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Taken,
    Gone,
    Failed,
}

const FOUR_WEEKS: u32 = 4 * 7 * 24 * 60 * 60;
const TOKEN_LIVES_SEC: i64 = 12 * 60 * 60;

fn is_base64_url(text: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
    !text.is_empty() && text.bytes().all(known)
}

/// The site, as the push services know it.
struct Sender {
    subject: String,
    public_key: String,
    key: EcdsaKeyPair,
}

impl Sender {
    /// None without keys, and with a pair nobody can sign with: the TypeScript stops at its start there.
    fn from_config(config: &Config) -> Option<Self> {
        static SAID: Once = Once::new();
        let (Some(public_key), Some(secret)) = (
            config.get("NEXT_PUBLIC_VAPID_PUBLIC_KEY"),
            config.get("VAPID_PRIVATE_KEY"),
        ) else {
            if config.get("NODE_ENV") == Some("production") {
                SAID.call_once(|| {
                    tracing::warn!("[push] VAPID keys not set — web push disabled.");
                });
            }
            return None;
        };
        let subject = config.get("VAPID_SUBJECT");
        let sender = Self::new(
            public_key,
            secret,
            subject.unwrap_or("mailto:support@eno.vn"),
        );
        if sender.is_none() {
            tracing::error!(
                "[push] the VAPID keys or their subject cannot be used — web push disabled"
            );
        }
        sender
    }

    fn new(public_key: &str, secret: &str, subject: &str) -> Option<Self> {
        let known = Url::parse(subject).is_ok_and(|url| matches!(url.scheme(), "https" | "mailto"));
        if !known || !is_base64_url(public_key) || !is_base64_url(secret) {
            return None;
        }
        let key = EcdsaKeyPair::from_private_key_and_public_key(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &base64::decode_lenient(secret),
            &base64::decode_lenient(public_key),
        )
        .ok()?;
        Some(Self {
            subject: subject.to_owned(),
            public_key: public_key.to_owned(),
            key,
        })
    }

    /// `Authorization`, for one push service and twelve hours.
    fn authorization(&self, endpoint: &Url, now_ms: i64) -> Option<String> {
        #[derive(Serialize)]
        struct Claims<'a> {
            aud: String,
            exp: i64,
            sub: &'a str,
        }
        let claims = Claims {
            aud: endpoint.origin().ascii_serialization(),
            exp: now_ms.div_euclid(1000) + TOKEN_LIVES_SEC,
            sub: &self.subject,
        };
        let head = base64::encode_url(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = base64::encode_url(serde_json::to_string(&claims).ok()?.as_bytes());
        let text = format!("{head}.{claims}");
        let signature = self.key.sign(&SystemRandom::new(), text.as_bytes()).ok()?;
        let signature = base64::encode_url(signature.as_ref());
        Some(format!("vapid t={text}.{signature}, k={}", self.public_key))
    }

    /// None where `web-push` refuses to send: a topic no service takes, or an address that is none.
    fn headers(
        &self,
        endpoint: &str,
        d: &PushDelivery,
        now_ms: i64,
    ) -> Option<Vec<(&'static str, String)>> {
        let topic = d.topic.as_deref().filter(|topic| !topic.is_empty());
        if topic.is_some_and(|topic| !is_base64_url(topic) || topic.len() > 32) {
            return None;
        }
        let url = Url::parse(endpoint).ok()?;
        let urgency = d.urgency.unwrap_or(Urgency::Normal);
        let mut headers = vec![
            ("TTL", d.ttl_sec.unwrap_or(FOUR_WEEKS).to_string()),
            ("Urgency", urgency.as_str().to_owned()),
            ("Content-Encoding", "aes128gcm".to_owned()),
        ];
        // Google's service of before 2016 knows no signature.
        if !endpoint.starts_with("https://android.googleapis.com/gcm/send") {
            headers.push(("Authorization", self.authorization(&url, now_ms)?));
        }
        headers.extend(topic.map(|topic| ("Topic", topic.to_owned())));
        Some(headers)
    }

    /// None also for a browser's key that nobody can write to.
    fn call(
        &self,
        endpoint: &str,
        key: &str,
        auth: &str,
        body: &str,
        d: &PushDelivery,
    ) -> Option<Call> {
        let headers = self.headers(endpoint, d, DbTime::now().millis())?;
        let mut salt = [0; 16];
        rand::fill(&mut salt).ok()?;
        let ours = PrivateKey::generate(&ECDH_P256).ok()?;
        let sealed = seal(body.as_bytes(), key, auth, &ours, &salt)?;
        let call = Call::post(endpoint).redirects(Redirects::HandBack);
        let call = headers
            .into_iter()
            .fold(call, |call, (name, value)| call.secret(name, value));
        Some(call.body("application/octet-stream", sealed))
    }
}

const RECORD: usize = 4096;
/// The byte that ends the text of a record, and the seal.
const OVERHEAD: usize = 1 + 16;

/// `aes128gcm`: only the browser that made `their_key` and `auth` can read it, not the push service that carries it.
fn seal(
    text: &[u8],
    their_key: &str,
    auth: &str,
    ours: &PrivateKey,
    salt: &[u8; 16],
) -> Option<Vec<u8>> {
    let (their_key, auth) = (
        base64::decode_lenient(their_key),
        base64::decode_lenient(auth),
    );
    if their_key.len() != 65 || auth.len() < 16 {
        return None;
    }
    let our_key = ours.compute_public_key().ok()?;
    let their_public = UnparsedPublicKey::new(&ECDH_P256, &their_key);
    let expand = |salt: &[u8], secret: &[u8], info: &[u8], out: &mut [u8]| {
        Hkdf::<Sha256>::new(Some(salt), secret)
            .expand(info, out)
            .ok()
    };
    let mut secret = [0; 32];
    let info = [b"WebPush: info\0", &their_key[..], our_key.as_ref()].concat();
    agree(ours, their_public, (), |shared| {
        expand(&auth, shared, &info, &mut secret).ok_or(())
    })
    .ok()?;
    let (mut key, mut base) = ([0; 16], [0; 12]);
    expand(salt, &secret, b"Content-Encoding: aes128gcm\0", &mut key)?;
    expand(salt, &secret, b"Content-Encoding: nonce\0", &mut base)?;
    let key = LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &key).ok()?);

    let mut out = salt.to_vec();
    out.extend(u32::try_from(RECORD).ok()?.to_be_bytes());
    out.push(u8::try_from(our_key.as_ref().len()).ok()?);
    out.extend(our_key.as_ref());
    let records: Vec<&[u8]> = text.chunks(RECORD - OVERHEAD).collect();
    for (at, record) in records.iter().enumerate() {
        let mut nonce = base;
        for (byte, count) in nonce[4..].iter_mut().zip((at as u64).to_be_bytes()) {
            *byte ^= count;
        }
        let mut sealed = record.to_vec();
        sealed.push(if at + 1 == records.len() { 2 } else { 1 });
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::empty(),
            &mut sealed,
        )
        .ok()?;
        out.extend(sealed);
    }
    Some(out)
}

const PUSH_HOSTS: [&str; 5] = [
    "googleapis.com",
    "push.services.mozilla.com",
    "notify.windows.com",
    "wns.windows.com",
    "push.apple.com",
];

/// `isAllowedPushEndpoint` of `src/lib/ssrf.ts`: only the push services of the browsers, because this server calls the address later.
#[must_use]
pub fn is_allowed_push_endpoint(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    let host = url.host_str().unwrap_or_default();
    let known = |known: &str| {
        host.strip_suffix(known)
            .is_some_and(|before| before.is_empty() || before.ends_with('.'))
    };
    url.scheme() == "https" && PUSH_HOSTS.into_iter().any(known)
}

#[cfg(test)]
#[path = "push_tests.rs"]
mod tests;
