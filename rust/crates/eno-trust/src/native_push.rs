//! `src/lib/native-push.ts`; unit `shared:lib#32`, note `shared-lib-32.md`.
//!
//! A notice to the apps of one person: Android through Firebase, iPhones through Apple. Without the settings of a service its devices are
//! not asked, and nothing here is an error. `chatPushPhoto` and `appImageUrl` of `src/lib/native-surfaces.ts` stand here as well, because
//! the push needs them and its crate is below `eno-listings`, which passes them on.
//!
//! ⚠️ Apple speaks HTTP/2 only. `eno-fetch` must be able to, or every push to an iPhone counts as failed (and no device is forgotten).
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, RSA_PKCS1_SHA256, RsaKeyPair,
};
use eno_base::edition::EditionConfig;
use eno_base::image_loader::{Origins, image_loader_url};
use eno_base::log::{ErrorInfo, log_error};
use eno_base::taxonomy::LICENCE_CHECK_SUBCATEGORIES;
use eno_core::cx::{Config, Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{Db, DbError, DbTime};
use eno_fetch::{Bounds, Call, Fetch};
use eno_send::native_push_reply::CHAT_CATEGORY;
use futures_util::stream::{self, StreamExt};
use js_compat::json::{parse, stringify};
use js_compat::text::{is_space, trim};
use js_compat::{base64, value};
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// One question to Google or Apple, its answer included.
const SERVICE: Bounds = Bounds::new(Duration::from_secs(30), 256 * 1024);
/// New: devices asked at the same time. The TypeScript asks all at once.
const AT_ONCE: usize = 4;
const PHOTO_WAIT: Duration = Duration::from_secs(2);

/// Sends the notice to every device of the person and answers how many took it. A device the service no longer knows is deleted.
///
/// `payload` is a `PushPayload` as JSON; of it `title`, `body`, `url` and `tag` are read.
///
/// # Errors
/// The database, or settings with which nobody can sign, or a login at Google that breaks off: then no device was asked.
pub async fn send_native_push_to_profile(
    cx: &Cx,
    profile_id: &str,
    payload: &Value,
) -> Result<u32, Error> {
    let apps = Apps::from_config(&cx.config);
    if apps.is_off() {
        return Ok(0);
    }
    let profile = profile_uuid(profile_id)?;
    let devices = devices_of(&cx.db, profile, None).await?;
    if devices.is_empty() {
        return Ok(0);
    }
    let push = Push {
        to: profile_id,
        payload,
        badge: crate::unread::badge_count_for(cx, profile).await,
    };
    let photo = |thread: String| async move { chat_push_photo(cx, &thread).await };
    let (sent, dead) = apps
        .deliver(&cx.fetch, &KEPT, &push, &devices, photo)
        .await?;
    if !dead.is_empty() {
        forget_devices(&cx.db, profile, &dead).await?;
    }
    Ok(sent)
}

/// The number on the icon of the person's iPhones, without a sound or a line: for the routes that mark something read. Runs after the
/// answer ([`Db::spawn_tracked`]). A failure is nobody's business: the next push carries the number too.
pub async fn sync_badge_to_profile(cx: &Cx, profile_id: &str) {
    if crate::push::by_next(&cx.config) {
        let Ok(profile) = profile_uuid(profile_id) else {
            return;
        };
        if let Err(error) = cx.bridge.sync_badge(profile).await {
            tracing::error!(%error, "[push] Next did not take a badge");
        }
        return;
    }
    let Some(apns) = Apns::from_config(&cx.config) else {
        return;
    };
    let Ok(profile) = profile_uuid(profile_id) else {
        return;
    };
    let Some(badge) = crate::unread::badge_count_for(cx, profile).await else {
        return;
    };
    let Ok(devices) = devices_of(&cx.db, profile, Some(IOS)).await else {
        return;
    };
    // Never deletes a device: that is for the push that people see.
    let _ = apns.sync_badge(&cx.fetch, &KEPT, badge, &devices).await;
}

fn profile_uuid(id: &str) -> Result<Uuid, Error> {
    Uuid::parse_str(id).map_err(|_| Error::Other("not the id of a profile".to_owned()))
}

const IOS: &str = "ios";
const ANDROID: &str = "android";

#[derive(Clone, Debug, sqlx::FromRow)]
struct Device {
    token: String,
    platform: String,
}

async fn devices_of(
    db: &Db,
    profile: Uuid,
    platform: Option<&str>,
) -> Result<Vec<Device>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT token, platform FROM "NativePushToken"
            WHERE "profileId" = $1 AND ($2::text IS NULL OR platform = $2) ORDER BY id"#,
    )
    .bind(profile)
    .bind(platform)
    .fetch_all(db)
    .await?)
}

async fn forget_devices(db: &Db, profile: Uuid, tokens: &[String]) -> Result<(), DbError> {
    sqlx::query(r#"DELETE FROM "NativePushToken" WHERE "profileId" = $1 AND token = ANY($2)"#)
        .bind(profile)
        .bind(tokens)
        .execute(db.one_write())
        .await?;
    Ok(())
}

/// What the two services gave us, kept by the process. Not kept by account: the settings do not change while it runs.
struct Kept {
    /// The token and its end, in milliseconds of the clock.
    fcm: Mutex<Option<(String, f64)>>,
    /// The signed text and its second.
    apns: Mutex<Option<(String, i64)>>,
}

impl Kept {
    const fn new() -> Self {
        Self {
            fcm: Mutex::new(None),
            apns: Mutex::new(None),
        }
    }
}

static KEPT: Kept = Kept::new();

fn read<T: Clone>(kept: &Mutex<Option<T>>) -> Option<T> {
    kept.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn keep<T>(kept: &Mutex<Option<T>>, value: T) {
    *kept.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
}

fn setting(config: &Config, name: &str) -> Option<String> {
    let value = trim(config.get(name)?);
    (!value.is_empty()).then(|| value.to_owned())
}

/// A key or a JSON file as it is, or in base64.
fn plain_or_base64(text: String) -> String {
    if text.starts_with('{') || text.contains("BEGIN") {
        text
    } else {
        String::from_utf8_lossy(&base64::decode_lenient(&text)).into_owned()
    }
}

/// The label and the bytes of the first PEM block.
fn pem_block(pem: &str) -> Option<(&str, Vec<u8>)> {
    let mut lines = pem.lines().map(str::trim_end);
    let label = lines.find_map(|line| {
        line.strip_prefix("-----BEGIN ")?
            .strip_suffix("-----")
            .filter(|label| *label != "EC PARAMETERS")
    })?;
    let mut text = String::new();
    for line in lines {
        if line
            .strip_prefix("-----END ")
            .and_then(|l| l.strip_suffix("-----"))
            == Some(label)
        {
            return Some((label, base64::decode_lenient(&text)));
        }
        text.push_str(line);
    }
    None
}

fn unfit(what: &str) -> Error {
    Error::Other(what.to_owned())
}

/// `<head>.<claims>`, each as JSON in base64url.
fn unsigned(head: &Value, claims: &Value) -> Result<String, Error> {
    let part = |v: &Value| stringify(v).map(|text| base64::encode_url(text.as_bytes()));
    Ok(format!("{}.{}", part(head)?, part(claims)?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Taken,
    /// The service does not know the device any more.
    Dead,
    Failed,
}

struct Push<'a> {
    to: &'a str,
    payload: &'a Value,
    badge: Option<i64>,
}

impl Push<'_> {
    fn text(&self, name: &str) -> Option<&str> {
        self.payload.get(name).and_then(Value::as_str)
    }
}

// ─── Android: Firebase ───

const FCM_SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
const OAUTH_URL: &str = "https://oauth2.googleapis.com/token";
const FCM_URL: &str = "https://fcm.googleapis.com";

struct Fcm {
    project_id: String,
    /// The service account's file.
    account: Value,
    oauth_url: String,
    url: String,
}

impl Fcm {
    fn from_config(config: &Config) -> Option<Self> {
        let project_id = setting(config, "FCM_PROJECT_ID")?;
        let account = plain_or_base64(setting(config, "FCM_CREDENTIALS")?);
        Some(Self {
            project_id,
            account: parse(&account).ok()?,
            oauth_url: OAUTH_URL.to_owned(),
            url: FCM_URL.to_owned(),
        })
    }

    fn assertion(&self, now_sec: i64) -> Result<String, Error> {
        let mut claims = Map::new();
        if let Some(email) = self.account.get("client_email") {
            claims.insert("iss".to_owned(), email.clone());
        }
        claims.insert("scope".to_owned(), json!(FCM_SCOPE));
        claims.insert("aud".to_owned(), json!(OAUTH_URL));
        claims.insert("iat".to_owned(), json!(now_sec));
        claims.insert("exp".to_owned(), json!(now_sec + 3600));
        let text = unsigned(
            &json!({ "alg": "RS256", "typ": "JWT" }),
            &Value::Object(claims),
        )?;
        let key = self.account.get("private_key").and_then(Value::as_str);
        let key = key
            .and_then(pem_block)
            .and_then(|(label, der)| match label {
                "PRIVATE KEY" => RsaKeyPair::from_pkcs8(&der).ok(),
                "RSA PRIVATE KEY" => RsaKeyPair::from_der(&der).ok(),
                _ => None,
            });
        let key = key.ok_or_else(|| unfit("FCM_CREDENTIALS: the private key cannot be used"))?;
        let mut signature = vec![0; key.public_modulus_len()];
        key.sign(
            &RSA_PKCS1_SHA256,
            &SystemRandom::new(),
            text.as_bytes(),
            &mut signature,
        )
        .map_err(|_| unfit("FCM: the request for a token could not be signed"))?;
        Ok(format!("{text}.{}", base64::encode_url(&signature)))
    }

    /// None when Google refuses. ⚠️ Two pushes that find no token both ask for one.
    async fn access_token(&self, fetch: &Fetch, kept: &Kept) -> Result<Option<String>, Error> {
        #[allow(clippy::cast_precision_loss)]
        let now = || DbTime::now().millis() as f64;
        if let Some((token, end)) = read(&kept.fcm)
            && end > now() + 60_000.0
        {
            return Ok(Some(token));
        }
        let assertion = self.assertion(DbTime::now().millis().div_euclid(1000))?;
        let call = Call::post(&self.oauth_url).body(
            "application/x-www-form-urlencoded",
            format!("grant_type=urn:ietf:params:oauth:grant-type:jwt-bearer&assertion={assertion}"),
        );
        let reply = fetch.send(call, SERVICE).await?;
        if !reply.ok() {
            return Ok(None);
        }
        let answer = reply.json().await?;
        if answer.is_null() {
            return Err(unfit("FCM: an empty answer to the request for a token"));
        }
        let token = answer.get("access_token");
        if !value::truthy(token) {
            return Ok(None);
        }
        let token = value::to_text(token);
        let lives = answer.get("expires_in").filter(|v| !v.is_null());
        let lives = lives.map_or(3600.0, |v| value::to_number(Some(v)));
        keep(&kept.fcm, (token.clone(), now() + lives * 1000.0));
        Ok(Some(token))
    }

    async fn send(&self, fetch: &Fetch, access: &str, device: &str, push: &Push<'_>) -> End {
        let url = format!("{}/v1/projects/{}/messages:send", self.url, self.project_id);
        let call = Call::post(url).bearer(access).json(&fcm_body(push, device));
        let Ok(reply) = fetch.send(call, SERVICE).await else {
            return End::Failed;
        };
        if reply.ok() {
            return End::Taken;
        }
        let answer = reply.json().await.unwrap_or(Value::Null);
        if fcm_token_is_dead(&answer) {
            End::Dead
        } else {
            End::Failed
        }
    }
}

/// `INVALID_ARGUMENT` alone does not say that the token is bad: a message that is too long gets it too.
fn fcm_token_is_dead(answer: &Value) -> bool {
    let at = |name: &str| answer.pointer(&format!("/error/{name}"));
    match at("status").and_then(Value::as_str) {
        Some("NOT_FOUND" | "UNREGISTERED") => true,
        Some("INVALID_ARGUMENT") => {
            let details = at("details").and_then(Value::as_array);
            let violations = details
                .into_iter()
                .flatten()
                .filter_map(|detail| detail.get("fieldViolations")?.as_array());
            violations.flatten().any(|violation| {
                violation.get("field").and_then(Value::as_str) == Some("message.token")
            })
        }
        _ => false,
    }
}

fn fcm_body(push: &Push<'_>, device: &str) -> Value {
    let mut shown = Map::new();
    if let Some(tag) = push.text("tag") {
        shown.insert("tag".to_owned(), json!(tag));
    }
    if let Some(badge) = push.badge {
        shown.insert("notificationCount".to_owned(), json!(badge));
    }
    let mut message = Map::new();
    message.insert("token".to_owned(), json!(device));
    message.insert("notification".to_owned(), alert(push));
    if let Some(url) = push.text("url").filter(|url| !url.is_empty()) {
        message.insert("data".to_owned(), json!({ "url": url }));
    }
    message.insert("android".to_owned(), json!({ "notification": shown }));
    json!({ "message": message })
}

fn alert(push: &Push<'_>) -> Value {
    json!({
        "title": push.text("title").unwrap_or_default(),
        "body": push.text("body").unwrap_or_default(),
    })
}

// ─── iPhones: Apple ───

struct Apns {
    key_id: String,
    team_id: String,
    key: String,
    /// The app, `apns-topic`.
    bundle_id: String,
    host: String,
}

/// What a push about a thread adds on an iPhone.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ChatExtras {
    /// The reader's profile: the app compares it with the account that is signed in before it sends a reply.
    to: String,
    photo: Option<String>,
}

impl Apns {
    fn from_config(config: &Config) -> Option<Self> {
        let production = config.get("APNS_PRODUCTION") == Some("true");
        Some(Self {
            key_id: setting(config, "APNS_KEY_ID")?,
            team_id: setting(config, "APNS_TEAM_ID")?,
            key: plain_or_base64(setting(config, "APNS_KEY")?),
            bundle_id: setting(config, "APNS_BUNDLE_ID")?,
            host: if production {
                "https://api.push.apple.com".to_owned()
            } else {
                "https://api.sandbox.push.apple.com".to_owned()
            },
        })
    }

    /// Apple takes one for an hour and wants no new one for each push: kept for 40 minutes.
    fn jwt(&self, kept: &Kept) -> Result<String, Error> {
        let now = DbTime::now().millis().div_euclid(1000);
        if let Some((jwt, at)) = read(&kept.apns)
            && now - at < 2400
        {
            return Ok(jwt);
        }
        let jwt = self.signed(now)?;
        keep(&kept.apns, (jwt.clone(), now));
        Ok(jwt)
    }

    fn signed(&self, now_sec: i64) -> Result<String, Error> {
        let text = unsigned(
            &json!({ "alg": "ES256", "kid": self.key_id }),
            &json!({ "iss": self.team_id, "iat": now_sec }),
        )?;
        let algorithm = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let key = pem_block(&self.key).and_then(|(label, der)| match label {
            "PRIVATE KEY" => EcdsaKeyPair::from_pkcs8(algorithm, &der).ok(),
            "EC PRIVATE KEY" => EcdsaKeyPair::from_private_key_der(algorithm, &der).ok(),
            _ => None,
        });
        let signature = key
            .ok_or_else(|| unfit("APNS_KEY: the private key cannot be used"))?
            .sign(&SystemRandom::new(), text.as_bytes())
            .map_err(|_| unfit("APNs: the token could not be signed"))?;
        Ok(format!("{text}.{}", base64::encode_url(signature.as_ref())))
    }

    /// None for a device id that cannot stand in a path: it is text of a visitor, and `../` or `?` would lead elsewhere.
    fn call(&self, jwt: &str, device: &str, kind: &str) -> Option<Call> {
        let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':' | b'-');
        (!device.is_empty() && device.bytes().all(plain)).then(|| {
            Call::post(format!("{}/3/device/{device}", self.host))
                .secret("authorization", format!("bearer {jwt}"))
                .header("apns-topic", &self.bundle_id)
                .header("apns-push-type", kind)
        })
    }

    async fn send(&self, fetch: &Fetch, jwt: &str, device: &str, body: &Value) -> End {
        let Some(call) = self.call(jwt, device, "alert") else {
            return End::Failed;
        };
        let Ok(reply) = fetch.send(call.json(body), SERVICE).await else {
            return End::Failed;
        };
        let status = reply.status();
        let Ok(answer) = reply.text().await else {
            return End::Failed;
        };
        if status == 200 {
            return End::Taken;
        }
        let answer = parse(&answer).unwrap_or(Value::Null);
        match answer.get("reason").and_then(Value::as_str) {
            Some("Unregistered" | "BadDeviceToken") => End::Dead,
            _ if status == 410 => End::Dead,
            _ => End::Failed,
        }
    }

    async fn sync_badge(
        &self,
        fetch: &Fetch,
        kept: &Kept,
        badge: i64,
        devices: &[Device],
    ) -> Result<(), Error> {
        if devices.is_empty() {
            return Ok(());
        }
        let jwt = self.jwt(kept)?;
        let body = json!({ "aps": { "badge": badge, "content-available": 1 } });
        // Collected first: a closure that borrows must not be part of a task that is spawned.
        let calls: Vec<_> = devices
            .iter()
            .filter_map(|device| self.call(&jwt, &device.token, "background"))
            .map(|call| fetch.send(call.header("apns-priority", "5").json(&body), SERVICE))
            .collect();
        let calls = stream::iter(calls).buffer_unordered(AT_ONCE);
        let _: Vec<_> = calls.collect().await;
        Ok(())
    }
}

/// The conversation a push is about: its tag names one, and it opens exactly that one. The tags of calls are others.
fn thread_of(tag: Option<&str>, url: Option<&str>) -> Option<String> {
    let id = tag?.strip_prefix("convo-")?;
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
    let known = (1..=64).contains(&id.len()) && id.bytes().all(plain);
    (known && url?.strip_prefix("/messages/") == Some(id)).then(|| id.to_owned())
}

/// The JSON for Apple. The badge is the whole number, never a step, and is left out when it could not be counted: 0 would clear it.
/// An app without the reply button or the photo ignores the keys it does not know.
fn apns_body(push: &Push<'_>, chat: Option<&ChatExtras>) -> Value {
    let mut aps = Map::new();
    let mut body = Map::new();
    aps.insert("alert".to_owned(), alert(push));
    aps.insert("sound".to_owned(), json!("default"));
    if let Some(badge) = push.badge {
        aps.insert("badge".to_owned(), json!(badge));
    }
    let photo = chat.and_then(|chat| chat.photo.as_deref());
    let photo = photo.filter(|photo| !photo.is_empty());
    if chat.is_some() {
        aps.insert("category".to_owned(), json!(CHAT_CATEGORY));
        if photo.is_some() {
            aps.insert("mutable-content".to_owned(), json!(1));
        }
    }
    body.insert("aps".to_owned(), Value::Object(aps));
    if let Some(url) = push.text("url") {
        body.insert("url".to_owned(), json!(url));
    }
    if let Some(chat) = chat {
        body.insert("to".to_owned(), json!(chat.to));
        if let Some(photo) = photo {
            body.insert("image".to_owned(), json!(photo));
        }
    }
    Value::Object(body)
}

// ─── Both ───

struct Apps {
    fcm: Option<Fcm>,
    apns: Option<Apns>,
}

impl Apps {
    fn from_config(config: &Config) -> Self {
        Self {
            fcm: Fcm::from_config(config),
            apns: Apns::from_config(config),
        }
    }

    fn is_off(&self) -> bool {
        self.fcm.is_none() && self.apns.is_none()
    }

    /// How many devices took it, and those to forget. The photo is read once, only for an iPhone and only for a thread; one that fails or
    /// takes over two seconds costs the photo, never the push.
    async fn deliver<F>(
        &self,
        fetch: &Fetch,
        kept: &Kept,
        push: &Push<'_>,
        devices: &[Device],
        photo: impl FnOnce(String) -> F,
    ) -> Result<(u32, Vec<String>), Error>
    where
        F: Future<Output = Result<Option<String>, Error>>,
    {
        let fcm = match &self.fcm {
            Some(fcm) => fcm.access_token(fetch, kept).await?.map(|t| (fcm, t)),
            None => None,
        };
        let apns = match &self.apns {
            Some(apns) => Some((apns, apns.jwt(kept)?)),
            None => None,
        };
        let iphone = apns.is_some() && devices.iter().any(|device| device.platform == IOS);
        let thread = iphone.then(|| thread_of(push.text("tag"), push.text("url")));
        let chat = match thread.flatten() {
            Some(thread) => Some(ChatExtras {
                to: push.to.to_owned(),
                photo: photo_in_time(photo(thread)).await,
            }),
            None => None,
        };
        let body = apns_body(push, chat.as_ref());
        let open = Open {
            fetch,
            push,
            fcm,
            apns,
            body,
        };
        // Collected first: a closure that borrows must not be part of a task that is spawned.
        let sends: Vec<_> = devices.iter().map(|device| open.send(device)).collect();
        let sends = stream::iter(sends).buffer_unordered(AT_ONCE);
        let ends: Vec<(End, &String)> = sends.collect().await;
        let sent = ends.iter().filter(|(end, _)| *end == End::Taken).count();
        let dead = ends.into_iter().filter(|(end, _)| *end == End::Dead);
        let dead = dead.map(|(_, token)| token.clone()).collect();
        Ok((u32::try_from(sent).unwrap_or(u32::MAX), dead))
    }
}

/// Logged in at the services, for one push.
struct Open<'a> {
    fetch: &'a Fetch,
    push: &'a Push<'a>,
    fcm: Option<(&'a Fcm, String)>,
    apns: Option<(&'a Apns, String)>,
    /// For Apple.
    body: Value,
}

impl Open<'_> {
    async fn send<'d>(&self, device: &'d Device) -> (End, &'d String) {
        let token = &device.token;
        let end = match (device.platform.as_str(), &self.fcm, &self.apns) {
            (ANDROID, Some((fcm, access)), _) => {
                fcm.send(self.fetch, access, token, self.push).await
            }
            (IOS, _, Some((apns, jwt))) => apns.send(self.fetch, jwt, token, &self.body).await,
            _ => End::Failed,
        };
        (end, token)
    }
}

async fn photo_in_time(
    photo: impl Future<Output = Result<Option<String>, Error>>,
) -> Option<String> {
    match tokio::time::timeout(PHOTO_WAIT, photo).await {
        Ok(Ok(photo)) => photo,
        Ok(Err(error)) => {
            let info = ErrorInfo {
                name: None,
                message: error.to_string(),
                stack: None,
            };
            let op = json!("native-push.chatPushPhoto");
            log_error(info, Map::from_iter([("op".to_owned(), op)]));
            None
        }
        Err(_) => None,
    }
}

// ─── From `src/lib/native-surfaces.ts` ───

/// The app's own address. Its widget and its notifications fetch photos from this host only.
pub const APP_ORIGIN: &str = "https://eno.vn";

/// Writes ` AND …` over `"Listing" l`: no visa and no permits on a surface of the app (`NOT_ON_APP_SURFACES`). A listing without a
/// subcategory stays.
pub fn push_not_on_app_surfaces(sql: &mut QueryBuilder<Postgres>) {
    let mut left_out = LICENCE_CHECK_SUBCATEGORIES.map(str::to_owned).to_vec();
    left_out.push("visa-runs".to_owned());
    sql.push(r#" AND (l."subcategorySlug" IS NULL OR l."subcategorySlug" <> ALL("#)
        .push_bind(left_out)
        .push("))");
}

/// The addresses the pictures of this process are written with.
#[must_use]
pub fn image_origins(config: &Config) -> Origins {
    let read = |name: &str| config.get(name).unwrap_or_default().to_owned();
    Origins {
        public: read("NEXT_PUBLIC_SUPABASE_URL"),
        internal: read("NEXT_PUBLIC_IMAGE_INTERNAL_ORIGIN"),
    }
}

/// Widths that Next's optimizer allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoWidth {
    Tile = 256,
    Notification = 640,
}

/// A listing's photo as a card asks the site's optimizer for it, on the app's address. None for everything the optimizer does not serve.
#[must_use]
pub fn app_image_url(src: &str, width: PhotoWidth, origins: &Origins) -> Option<String> {
    app_image_url_with(src, |src| {
        image_loader_url(src, width as u32, Some(60), origins)
    })
}

fn app_image_url_with(src: &str, loader: impl FnOnce(&str) -> String) -> Option<String> {
    let local = src.starts_with('/') && !src.starts_with("//") && !src.starts_with("/\\");
    if !local && !is_https_with_path(src) {
        return None;
    }
    // A file of our own that the loader serves as it is, is no photo of a listing.
    let path = loader(src);
    path.starts_with("/_next/image?")
        .then(|| format!("{APP_ORIGIN}{path}"))
}

/// `/^https:\/\/[^/\\\s?#@]+\//i`
fn is_https_with_path(src: &str) -> bool {
    const SCHEME: &str = "https://";
    let Some((scheme, rest)) = src.split_at_checked(SCHEME.len()) else {
        return false;
    };
    let end = rest.find(|c| matches!(c, '/' | '\\' | '?' | '#' | '@') || is_space(c));
    scheme.eq_ignore_ascii_case(SCHEME)
        && end.is_some_and(|end| end > 0 && rest[end..].starts_with('/'))
}

/// The first text in a stored list of photos. If that one cannot be used there is no photo: the next is not tried.
#[must_use]
pub fn first_photo(images: &str, width: PhotoWidth, origins: &Origins) -> Option<String> {
    app_image_url(&first_text(images)?, width, origins)
}

fn first_text(images: &str) -> Option<String> {
    let Ok(Value::Array(images)) = parse(images) else {
        return None;
    };
    images.into_iter().find_map(|image| match image {
        Value::String(image) => Some(image),
        _ => None,
    })
}

/// The photo of the listing a conversation is about, for its notification. None without a listing, for one the public cannot see now, for
/// a teacher (whose photo is a face), for the desks, and for what [`push_not_on_app_surfaces`] leaves out.
///
/// # Errors
/// The database, or an edition whose desks cannot be resolved.
pub async fn chat_push_photo(cx: &Cx, conversation_id: &str) -> Result<Option<String>, Error> {
    let images = conversation_images(cx, conversation_id).await?;
    let origins = image_origins(&cx.config);
    Ok(images.and_then(|images| first_photo(&images, PhotoWidth::Notification, &origins)))
}

/// The stored list of photos.
async fn conversation_images(cx: &Cx, conversation_id: &str) -> Result<Option<String>, Error> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    let scope = EditionScope::new(cx.db.clone(), &edition)
        .scoped_listing(None, false)
        .await
        .map_err(|error| Error::Other(error.to_string()))?;
    let mut sql = QueryBuilder::new(
        r#"SELECT l.images FROM "Conversation" c JOIN "Listing" l ON l.id = c."listingId" WHERE c.id = "#,
    );
    sql.push_bind(conversation_id)
        .push(" AND l.verified AND l.status = 'active'");
    push_not_on_app_surfaces(&mut sql);
    if let Some(seller) = scope.seller {
        if let Some(ids) = seller.r#in {
            sql.push(r#" AND l."sellerId" = ANY("#)
                .push_bind(ids)
                .push(")");
        }
        if let Some(ids) = seller.not_in {
            sql.push(r#" AND l."sellerId" <> ALL("#)
                .push_bind(ids)
                .push(")");
        }
    }
    if let Some(category) = scope.category_not {
        sql.push(r#" AND l."categoryId" <> "#).push_bind(category);
    }
    let images = sql.build_query_scalar().fetch_optional(&cx.db).await;
    Ok(images.map_err(DbError::from)?)
}

#[cfg(test)]
#[path = "native_push_tests.rs"]
mod tests;
