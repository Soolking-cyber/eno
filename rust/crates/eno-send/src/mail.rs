//! `src/lib/mail.ts`; unit `shared:lib#30`, note `shared-lib-30.md`.
//!
//! Email through Resend. ⛔ Only [`Mailer::send`] (sign-in, identity checks, payouts) falls over to our own mail server when Resend is down.
//! The digest and the teacher jobs wait instead: hundreds of messages would spoil the name of that server, which sign-in then needs.

mod mime;
mod smtp;

use std::{
    fmt,
    sync::{Arc, Once},
    time::Duration,
};

use eno_base::edition::Edition;
use eno_core::cx::{Config, Cx};
use eno_fetch::{Bounds, Call, Failure, Fetch, Reply};
use js_compat::{
    json, number,
    text::{is_space, to_lower_case, trim, utf16_len, utf16_slice, utf16_truncate},
    value::{to_number, truthy},
};
use serde_json::{Map, Value, json as value};
use time::OffsetDateTime;
use tokio::{sync::Semaphore, time::timeout};

use smtp::Relay;

const DEFAULT_FROM: &str = "eno.vn <no-reply@eno.vn>";
const RESEND: &str = "https://api.resend.com";
/// What the package `resend` 6.51.0 calls itself.
const RESEND_AGENT: &str = "resend-node:6.51.0";

/// How long a visitor waits for Resend. ⛔ The call goes on afterwards: a stopped one may be delivered all the same.
const PATIENCE: Duration = Duration::from_secs(8);
/// How long the call itself may take (decision 50), and the most an answer about 100 messages can need.
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(30), 1024 * 1024);
const SMTP_PATIENCE: Duration = Duration::from_secs(20);
/// At most two connections to our mail server at once, in the whole process.
static SMTP_PLACES: Semaphore = Semaphore::const_new(2);
const MOST_IN_A_BATCH: usize = 100;

#[derive(Clone, Default)]
pub struct MailAttachment {
    /// ⛔ Everybody on the way can read it: never a name, a passport number or a date of birth.
    pub filename: String,
    pub content_b64: String,
    pub content_type: Option<String>,
}

#[derive(Clone, Default)]
pub struct MailMessage {
    pub to: String,
    pub subject: String,
    pub html: String,
    pub text: Option<String>,
    pub headers: Vec<(String, String)>,
    /// Only [`Mailer::send`] takes them.
    pub attachments: Vec<MailAttachment>,
    /// The name shown as the sender; the address stays ours. A batch ignores it.
    pub from_name: Option<String>,
}

impl fmt::Debug for MailAttachment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MailAttachment")
    }
}

impl fmt::Debug for MailMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MailMessage")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatchResult {
    /// For each message whether Resend took it.
    pub ok: Vec<bool>,
    /// Whether asking again, with the same key, can help.
    pub retryable: bool,
    pub retry_after_ms: Option<f64>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnceOutcome {
    /// Keep the claim.
    Sent,
    /// Certainly not sent: the claim may be released.
    Refused,
    /// ⛔ It may have been sent. Keep the claim: a lost email is better than two.
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OnceResult {
    pub outcome: OnceOutcome,
    /// Every later message of this run would fail in the same way.
    pub stop_run: bool,
    /// Resend's name for the error; `disabled`, `no_id` and `network` are ours.
    pub name: Option<String>,
    pub retry_after_ms: Option<f64>,
}

/// Errors that say Resend is down, not that the message is wrong.
const DOWN: [&str; 9] = [
    "rate_limit_exceeded",
    "daily_quota_exceeded",
    "monthly_quota_exceeded",
    "internal_server_error",
    "application_error",
    "invalid_api_key",
    "missing_api_key",
    "restricted_api_key",
    "invalid_access",
];

/// Errors after which a batch may be sent again.
const RETRYABLE: [&str; 4] = [
    "rate_limit_exceeded",
    "internal_server_error",
    "application_error",
    "concurrent_idempotent_requests",
];

/// Errors that prove the message was refused before it was looked at. ⛔ By name, never by status: a 409 proves nothing.
const NOTHING_SENT: [&str; 13] = [
    "rate_limit_exceeded",
    "daily_quota_exceeded",
    "monthly_quota_exceeded",
    "validation_error",
    "missing_required_field",
    "invalid_parameter",
    "invalid_from_address",
    "invalid_attachment",
    "invalid_idempotency_key",
    "invalid_access",
    "invalid_api_key",
    "restricted_api_key",
    "missing_api_key",
];

/// Of those, the ones every later message would meet as well.
const STOP_RUN: [&str; 8] = [
    "daily_quota_exceeded",
    "monthly_quota_exceeded",
    "invalid_access",
    "invalid_api_key",
    "restricted_api_key",
    "missing_api_key",
    "invalid_idempotency_key",
    "invalid_from_address",
];

#[derive(Clone)]
struct Resend {
    key: String,
    base: String,
    agent: String,
}

/// Cheap to make: the settings, and a handle for calls.
#[derive(Clone)]
pub struct Mailer {
    fetch: Fetch,
    resend: Option<Resend>,
    from: Sender,
    smtp: Option<(Arc<Relay>, Sender)>,
    patience: Duration,
}

/// It holds a key and a password.
impl fmt::Debug for Mailer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Mailer")
    }
}

/// `Name <address>`, or an address alone.
#[derive(Clone)]
struct Sender {
    whole: String,
    address: String,
}

impl Sender {
    fn new(whole: &str) -> Self {
        // /<([^>]+)>/
        let inside = whole.match_indices('<').find_map(|(at, _)| {
            let (inside, _) = whole[at + 1..].split_once('>')?;
            (!inside.is_empty()).then_some(inside)
        });
        Self {
            whole: whole.to_owned(),
            address: trim(inside.unwrap_or(whole)).to_owned(),
        }
    }

    /// The header for one message: another name, the same address. ⚠️ What could end the name or the line is taken out, not escaped: the
    /// name comes from a seller's row.
    fn named(&self, name: Option<&str>) -> String {
        let name = name
            .unwrap_or_default()
            .replace(['"', '<', '>', '\\', '\r', '\n'], "");
        let words: Vec<&str> = name
            .split(is_space)
            .filter(|word| !word.is_empty())
            .collect();
        let name = utf16_truncate(&words.join(" "), 64);
        if name.is_empty() {
            self.whole.clone()
        } else {
            format!("\"{name}\" <{}>", self.address)
        }
    }
}

/// What the package `resend` makes of an answer.
enum Answer {
    /// Its `data`.
    Done(Value),
    Failed(Refusal),
}

struct Refusal {
    name: Option<String>,
    /// From the body, not from the HTTP answer. `None` also when no answer came.
    status: Option<f64>,
    message: String,
    retry_after_ms: Option<f64>,
}

impl Refusal {
    fn has_name_in(&self, names: &[&str]) -> bool {
        self.name
            .as_deref()
            .is_some_and(|name| names.contains(&name))
    }

    /// No answer, a limit, or a fault of the service.
    fn is_theirs(&self) -> bool {
        self.status
            .is_none_or(|status| status == 429.0 || status >= 500.0)
    }

    fn log_name(&self) -> &str {
        self.name.as_deref().unwrap_or("undefined")
    }
}

/// No answer in the time we wait, or a call that cannot be written.
struct Thrown;

impl Mailer {
    /// `site_name`: ⛔ the mail server, its account and its sender must all be of this site, or it is not used. The licensed marketplace
    /// must never send for another site.
    #[must_use]
    pub fn new(config: &Config, fetch: Fetch, site_name: &str) -> Self {
        let setting = |name: &str, default: &str| config.get(name).unwrap_or(default).to_owned();
        let resend = config.get("RESEND_API_KEY").map(|key| Resend {
            key: key.to_owned(),
            base: setting("RESEND_BASE_URL", RESEND),
            agent: setting("RESEND_USER_AGENT", RESEND_AGENT),
        });
        let smtp = our_server(config, site_name);
        if smtp.is_none() && config.get("MAIL_SMTP_HOST").is_some() {
            static SAID: Once = Once::new();
            SAID.call_once(|| {
                tracing::warn!("[mail] MAIL_SMTP_* set but the SMTP fallback is DISABLED — host, user and From must all be on {site_name}. Using Resend only.");
            });
        }
        Self {
            fetch,
            resend,
            from: Sender::new(config.get("MAIL_FROM").unwrap_or(DEFAULT_FROM)),
            smtp,
            patience: PATIENCE,
        }
    }

    #[must_use]
    pub fn of(cx: &Cx) -> Self {
        let site_name = Edition::Marketplace.site_name();
        Self::new(&cx.config, cx.fetch.clone(), site_name)
    }

    /// Whether Resend has a key. Our own mail server does not count: the jobs that ask this must not use it.
    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.resend.is_some()
    }

    #[must_use]
    pub fn from_header(&self, name: Option<&str>) -> String {
        self.from.named(name)
    }

    /// One email. False when it was not accepted. ⚠️ An answer that comes too late, followed by our own server, can make two: a second
    /// sign-in link does no harm, a missing one does.
    pub async fn send(&self, message: &MailMessage) -> bool {
        let who = mask_email(&message.to);
        let Some(resend) = &self.resend else {
            if self.smtp.is_some() {
                return self.send_ourselves(message, &who).await;
            }
            tracing::warn!("[mail] RESEND_API_KEY not set — email disabled (skipped {who})");
            return false;
        };
        let from = self.from_header(message.from_name.as_deref());
        let body = payload(&from, message, true);
        match self.wait_for(resend.call("/emails", &body, "")).await {
            Ok(Answer::Done(_)) => true,
            Ok(Answer::Failed(refusal)) => {
                let name = refusal.log_name();
                if self.smtp.is_some() && (refusal.is_theirs() || refusal.has_name_in(&DOWN)) {
                    tracing::warn!("[mail] resend unavailable — falling over to smtp {who} {name}");
                    return self.send_ourselves(message, &who).await;
                }
                let text = masked(&refusal.message);
                tracing::error!(
                    status = refusal.status,
                    "[mail] send failed {who} {name} {text}"
                );
                false
            }
            Err(Thrown) if self.smtp.is_some() => {
                tracing::warn!("[mail] resend threw — falling over to smtp {who}");
                self.send_ourselves(message, &who).await
            }
            Err(Thrown) => {
                tracing::error!("[mail] send threw {who}");
                false
            }
        }
    }

    /// Up to 100 messages in one request. The same `key` with the same messages is safe to repeat for 24 hours. A bad address fails only
    /// its own message.
    pub async fn send_batch(&self, messages: &[MailMessage], key: &str) -> BatchResult {
        let count = messages.len();
        let none = |error: &str, retryable: bool, retry_after_ms: Option<f64>| BatchResult {
            ok: vec![false; count],
            retryable,
            retry_after_ms,
            error: Some(error.to_owned()),
        };
        let Some(resend) = &self.resend else {
            tracing::warn!("[mail] RESEND_API_KEY not set — batch of {count} skipped");
            return none("disabled", false, None);
        };
        if messages.is_empty() {
            return BatchResult {
                ok: Vec::new(),
                retryable: false,
                retry_after_ms: None,
                error: None,
            };
        }
        if count > MOST_IN_A_BATCH {
            return none("batch_too_large", false, None);
        }
        let from = &self.from.whole;
        let body = messages.iter().map(|m| payload(from, m, false)).collect();
        let call = resend
            .call("/emails/batch", &Value::Array(body), key)
            .header("x-batch-validation", "permissive");
        let rows = match ask(&self.fetch, call).await {
            Ok(Answer::Done(data)) => refused_rows(&data),
            Ok(Answer::Failed(refusal)) => {
                let name = refusal.log_name();
                tracing::error!(
                    status = refusal.status,
                    "[mail] batch failed {count} {name}"
                );
                let retryable = refusal.is_theirs() || refusal.has_name_in(&RETRYABLE);
                return BatchResult {
                    error: refusal.name,
                    ..none("", retryable, refusal.retry_after_ms)
                };
            }
            Err(Thrown) => None,
        };
        let Some(rows) = rows else {
            tracing::error!("[mail] batch threw {count}");
            return none("network", true, None);
        };
        let mut ok = vec![true; count];
        for (index, message) in &rows {
            let row = index.filter(|&index| index < count);
            let to = row.map_or("", |row| messages[row].to.as_str());
            tracing::error!(
                "[mail] batch row refused {} {}",
                mask_email(to),
                masked(message)
            );
            if let Some(row) = row {
                ok[row] = false;
            }
        }
        BatchResult {
            ok,
            retryable: false,
            retry_after_ms: None,
            error: (!rows.is_empty()).then(|| "rows_refused".to_owned()),
        }
    }

    /// ⛔ One email that must never arrive twice. The caller claims its rows first and makes `key` from what it claimed. `after_unknown`: an
    /// earlier try with this key may have been accepted.
    pub async fn send_once(
        &self,
        message: &MailMessage,
        key: &str,
        after_unknown: bool,
    ) -> OnceResult {
        let who = mask_email(&message.to);
        let unknown = |name: Option<String>, retry_after_ms: Option<f64>| OnceResult {
            outcome: OnceOutcome::Unknown,
            stop_run: false,
            name,
            retry_after_ms,
        };
        let Some(resend) = &self.resend else {
            tracing::warn!("[mail] RESEND_API_KEY not set — email disabled (skipped {who})");
            return OnceResult {
                outcome: OnceOutcome::Refused,
                stop_run: true,
                name: Some("disabled".to_owned()),
                retry_after_ms: None,
            };
        };
        let from = self.from_header(message.from_name.as_deref());
        let body = payload(&from, message, false);
        let refusal = match self.wait_for(resend.call("/emails", &body, key)).await {
            Ok(Answer::Done(data)) if truthy(data.get("id")) => {
                return OnceResult {
                    outcome: OnceOutcome::Sent,
                    ..unknown(None, None)
                };
            }
            Ok(Answer::Done(_)) => {
                tracing::error!("[mail] once: no id and no error {who}");
                return unknown(Some("no_id".to_owned()), None);
            }
            Ok(Answer::Failed(refusal)) => refusal,
            Err(Thrown) => {
                tracing::error!("[mail] once threw {who}");
                return unknown(Some("network".to_owned()), None);
            }
        };
        let (name, status) = (refusal.log_name(), refusal.status);
        if !after_unknown && status.is_some() && refusal.has_name_in(&NOTHING_SENT) {
            tracing::error!(status, "[mail] once refused {who} {name}");
            return OnceResult {
                outcome: OnceOutcome::Refused,
                stop_run: refusal.has_name_in(&STOP_RUN),
                name: refusal.name,
                retry_after_ms: refusal.retry_after_ms,
            };
        }
        tracing::error!(status, "[mail] once unclear {who} {name}");
        unknown(refusal.name, refusal.retry_after_ms)
    }

    /// Asks in a task of its own and waits [`PATIENCE`] for it.
    async fn wait_for(&self, call: Call) -> Result<Answer, Thrown> {
        let fetch = self.fetch.clone();
        let asking = tokio::spawn(async move { ask(&fetch, call).await });
        match timeout(self.patience, asking).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) | Err(_) => Err(Thrown),
        }
    }

    async fn send_ourselves(&self, message: &MailMessage, who: &str) -> bool {
        let Some((relay, from)) = &self.smtp else {
            return false;
        };
        let from = from.named(message.from_name.as_deref());
        let id = uuid();
        let mail = id.and_then(|id| mime::compose(&from, message, &id, OffsetDateTime::now_utc()));
        let Some(mail) = mail else {
            tracing::error!("[mail] smtp fallback failed {who} API");
            return false;
        };
        let relay = relay.clone();
        let sending = tokio::spawn(async move {
            let _place = SMTP_PLACES.acquire().await;
            relay.deliver(&mail).await
        });
        match timeout(SMTP_PATIENCE, sending).await {
            Ok(Ok(Ok(()))) => true,
            Ok(Ok(Err(stopped))) => {
                tracing::error!("[mail] smtp fallback failed {who} {stopped}");
                false
            }
            Ok(Err(_)) | Err(_) => {
                tracing::error!("[mail] smtp fallback failed {who} timeout");
                false
            }
        }
    }
}

fn our_server(config: &Config, site_name: &str) -> Option<(Arc<Relay>, Sender)> {
    let host = config.get("MAIL_SMTP_HOST")?;
    let user = config.get("MAIL_SMTP_USER")?;
    let pass = config.get("MAIL_SMTP_PASS")?;
    let from = Sender::new(config.get("MAIL_SMTP_FROM").unwrap_or(user));
    let ours = |value: &str| {
        let value = to_lower_case(value);
        value == site_name
            || value
                .strip_suffix(site_name)
                .is_some_and(|rest| rest.ends_with(['@', '.']))
    };
    if !(ours(host) && ours(user) && ours(&from.address)) {
        return None;
    }
    let port = config
        .get("MAIL_SMTP_PORT")
        .map_or(465.0, number::from_text);
    let port = if port.is_nan() || port == 0.0 {
        // nodemailer's default for a server that is not encrypted from the start.
        Some(587)
    } else {
        number::to_string(port).parse().ok()
    };
    let relay = Relay {
        host: host.to_owned(),
        port,
        implicit_tls: port == Some(465),
        user: user.to_owned(),
        pass: pass.to_owned(),
        tls: None,
    };
    Some((Arc::new(relay), from))
}

impl Resend {
    fn call(&self, path: &str, body: &Value, key: &str) -> Call {
        let call = Call::post(format!("{}{path}", self.base))
            .bearer(&self.key)
            .agent(&self.agent)
            .json(body);
        if key.is_empty() {
            call
        } else {
            call.header("idempotency-key", key)
        }
    }
}

/// One message as the package `resend` writes it: its order of keys, and none for what is missing.
fn payload(from: &str, message: &MailMessage, with_files: bool) -> Value {
    let mut out = Map::new();
    if with_files && !message.attachments.is_empty() {
        let files = message.attachments.iter().map(|file| {
            let mut out = Map::new();
            out.insert("content".into(), file.content_b64.as_str().into());
            out.insert("filename".into(), file.filename.as_str().into());
            if let Some(kind) = &file.content_type {
                out.insert("content_type".into(), kind.as_str().into());
            }
            Value::Object(out)
        });
        out.insert("attachments".into(), files.collect());
    }
    out.insert("from".into(), from.into());
    if !message.headers.is_empty() {
        let headers = message.headers.iter();
        let headers: Map<String, Value> = headers
            .map(|(name, text)| (name.clone(), value!(text)))
            .collect();
        out.insert("headers".into(), headers.into());
    }
    out.insert("html".into(), message.html.as_str().into());
    out.insert("subject".into(), message.subject.as_str().into());
    if let Some(text) = &message.text {
        out.insert("text".into(), text.as_str().into());
    }
    out.insert("to".into(), message.to.as_str().into());
    Value::Object(out)
}

async fn ask(fetch: &Fetch, call: Call) -> Result<Answer, Thrown> {
    let no_answer = |status: Option<f64>, retry_after_ms: Option<f64>| {
        Answer::Failed(Refusal {
            name: Some("application_error".to_owned()),
            status,
            message: String::new(),
            retry_after_ms,
        })
    };
    let reply = match fetch.send(call, BOUNDS).await {
        Ok(reply) => reply,
        Err(Failure::BadCall) => return Err(Thrown),
        Err(_) => return Ok(no_answer(None, None)),
    };
    if reply.ok() {
        let data = reply.json().await;
        return Ok(data.map_or_else(|_| no_answer(None, None), Answer::Done));
    }
    let status = f64::from(reply.status());
    let retry_after_ms = retry_after(&reply);
    let text = reply.text().await.ok();
    let Some(error) = text.and_then(|text| json::parse(&text).ok()) else {
        return Ok(no_answer(Some(status), retry_after_ms));
    };
    if !truthy(Some(&error)) {
        // As the package hands it on: neither data nor an error.
        return Ok(Answer::Done(Value::Null));
    }
    let text = |key: &str| error.get(key).and_then(Value::as_str).map(str::to_owned);
    Ok(Answer::Failed(Refusal {
        name: text("name"),
        status: error
            .get("statusCode")
            .filter(|status| !status.is_null())
            .map(|status| to_number(Some(status))),
        message: text("message").unwrap_or_default(),
        retry_after_ms,
    }))
}

fn retry_after(reply: &Reply) -> Option<f64> {
    let mut values = reply.headers().get_all("retry-after").iter();
    let (first, second) = (values.next()?, values.next());
    let seconds = number::from_text(first.to_str().ok()?);
    (second.is_none() && seconds.is_finite() && seconds > 0.0).then_some(seconds * 1000.0)
}

/// The messages of a batch that were refused, by their place, with the reason. `None` where TypeScript cannot read the list.
fn refused_rows(data: &Value) -> Option<Vec<(Option<usize>, String)>> {
    let errors = match data.get("errors") {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(errors) => errors.as_array()?,
    };
    let row = |error: &Value| {
        if error.is_null() {
            return None;
        }
        let index = error.get("index").and_then(Value::as_f64);
        // 1.0 and 1 are the same number in JavaScript.
        let index = index.and_then(|index| number::to_string(index).parse().ok());
        let message = error.get("message").and_then(Value::as_str);
        Some((index, message.unwrap_or_default().to_owned()))
    };
    errors.iter().map(row).collect()
}

fn uuid() -> Option<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).ok()?;
    let id = uuid::Builder::from_random_bytes(bytes).into_uuid();
    Some(id.to_string())
}

/// `a…e@gmail.com`: enough to tell two failures apart, too little to be an address book.
fn mask_email(address: &str) -> String {
    let Some((local, domain)) = address
        .rsplit_once('@')
        .filter(|(local, _)| !local.is_empty())
    else {
        return "***".to_owned();
    };
    let length = utf16_len(local);
    if length > 1 {
        let (first, last) = (utf16_slice(local, 0, Some(1)), utf16_slice(local, -1, None));
        format!("{first}…{last}@{domain}")
    } else {
        format!("*@{domain}")
    }
}

/// Another service's words, without the addresses in them.
fn masked(text: &str) -> String {
    let words: Vec<String> = text
        .split(is_space)
        .map(|word| {
            if word.contains('@') {
                mask_email(word)
            } else {
                word.to_owned()
            }
        })
        .collect();
    words.join(" ")
}

/// `mailEnabled()`
#[must_use]
pub fn mail_enabled(cx: &Cx) -> bool {
    cx.config.get("RESEND_API_KEY").is_some()
}

/// [`Mailer::send`] with the settings of the service.
pub async fn send_mail(cx: &Cx, message: &MailMessage) -> bool {
    Mailer::of(cx).send(message).await
}

/// [`Mailer::send_batch`] with the settings of the service.
pub async fn send_mail_batch(cx: &Cx, messages: &[MailMessage], key: &str) -> BatchResult {
    Mailer::of(cx).send_batch(messages, key).await
}

/// [`Mailer::send_once`] with the settings of the service.
pub async fn send_mail_once(
    cx: &Cx,
    message: &MailMessage,
    key: &str,
    after_unknown: bool,
) -> OnceResult {
    Mailer::of(cx).send_once(message, key, after_unknown).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Mutex;

    use eno_bridge::Bridge;
    use eno_db::{Db, DbConfig};
    use eno_fetch::HangUp;
    use serde::Deserialize;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;
    use smtp::tests::{Heard, Script, server};

    /// What `oracle/mail.ts` recorded: the settings, the answers, then a case a line.
    const RECORDED: &str = include_str!("../tests/fixtures/shared-lib-30-mail.json");

    #[derive(Deserialize)]
    struct Case {
        env: usize,
        op: String,
        msg: Value,
        #[serde(default)]
        key: Option<String>,
        #[serde(default)]
        after: bool,
        answer: Value,
        result: Value,
        asked: Value,
        mail: Option<Value>,
    }

    type Asked = Arc<Mutex<Vec<String>>>;

    fn text(value: &Value, key: &str) -> Option<String> {
        Some(value.get(key)?.as_str()?.to_owned())
    }

    fn message(value: &Value) -> MailMessage {
        let empty = Map::new();
        let headers = value.get("headers").and_then(Value::as_object);
        let files = value.get("attachments").and_then(Value::as_array);
        MailMessage {
            to: text(value, "to").unwrap(),
            subject: text(value, "subject").unwrap(),
            html: text(value, "html").unwrap(),
            text: text(value, "text"),
            headers: headers
                .unwrap_or(&empty)
                .iter()
                .map(|(name, value)| (name.clone(), value.as_str().unwrap().to_owned()))
                .collect(),
            attachments: files
                .into_iter()
                .flatten()
                .map(|file| MailAttachment {
                    filename: text(file, "filename").unwrap(),
                    content_b64: text(file, "content").unwrap(),
                    content_type: text(file, "contentType"),
                })
                .collect(),
            from_name: text(value, "fromName"),
        }
    }

    /// Resend on this machine: gives every question the answer set last, `None` hangs up.
    async fn resend() -> (String, Asked, Arc<Mutex<Option<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (asked, answer) = (Asked::default(), Arc::new(Mutex::new(None::<String>)));
        let (kept, given) = (asked.clone(), answer.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut got = Vec::new();
                loop {
                    let mut piece = [0; 8192];
                    let size = stream.read(&mut piece).await.unwrap();
                    got.extend_from_slice(&piece[..size]);
                    let text = String::from_utf8_lossy(&got);
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length = head.split("content-length: ").nth(1).unwrap();
                    let length: usize = length.lines().next().unwrap().parse().unwrap();
                    if size == 0 || body.len() >= length {
                        break;
                    }
                }
                kept.lock().unwrap().push(String::from_utf8(got).unwrap());
                let answer = given.lock().unwrap().clone();
                if let Some(answer) = answer {
                    stream.write_all(answer.as_bytes()).await.unwrap();
                }
            }
        });
        (url, asked, answer)
    }

    fn http(answer: &Value) -> Option<String> {
        let body = answer.get("body")?.as_str().unwrap();
        let mut out = format!("HTTP/1.1 {} X\r\n", answer["status"]);
        for (name, value) in answer["headers"].as_object().unwrap() {
            out.push_str(&format!("{name}: {}\r\n", value.as_str().unwrap()));
        }
        Some(format!("{out}Content-Length: {}\r\n\r\n{body}", body.len()))
    }

    fn config(env: &Value) -> Config {
        let value = |v: &Value| v.as_str().unwrap().to_owned();
        let env = env.as_object().unwrap().iter();
        Config::new(env.map(|(name, v)| (name.clone(), value(v))))
    }

    /// ⛔ With both services on this machine: the recorded settings name the real ones.
    fn local(env: &Value, url: &str, relay: &Relay) -> Mailer {
        let fetch = Fetch::inside(HangUp::Fails, &[url]).unwrap();
        let mut mailer = Mailer::new(&config(env), fetch, "eno.vn");
        if let Some(resend) = &mut mailer.resend {
            resend.base = url.to_owned();
        }
        if let Some((there, _)) = &mut mailer.smtp {
            *there = Arc::new(relay.clone());
        }
        mailer
    }

    fn heard_from(heard: &Heard) -> Option<String> {
        let heard = heard.lock().unwrap();
        let from = heard
            .iter()
            .find_map(|line| line.strip_prefix("MAIL FROM:<"))?;
        Some(from.trim_end_matches('>').to_owned())
    }

    #[tokio::test]
    async fn every_answer_of_resend_means_what_it_means_in_typescript() {
        let lines = json::parse(RECORDED).unwrap();
        let lines = lines.as_array().unwrap();
        let (envs, answers) = (&lines[0], &lines[1]);
        let (url, asked, answer) = resend().await;
        let implicit_tls = true;
        let (relay, heard) = server(Script {
            implicit_tls,
            ..Script::default()
        })
        .await;
        let short =
            value!({ "to": "u@example.com", "subject": "s", "html": "<p>h</p>", "text": "t" });
        let list_headers = value!({ "List-Unsubscribe": "<https://eno.vn/api/unsubscribe?token=x>", "List-Unsubscribe-Post": "List-Unsubscribe=One-Click" });
        let pair = value!([short, { "to": "u@example.com", "subject": "s", "html": "<p>h</p>", "fromName": "X", "headers": list_headers }]);
        let many = Value::Array(vec![value!({ "to": "a", "subject": "", "html": "" }); 101]);
        let mut fallen = 0;
        for line in &lines[2..] {
            let case: Case = serde_json::from_value(line.clone()).unwrap();
            let gives = case.answer.as_u64().map(|at| usize::try_from(at).unwrap());
            let gives = gives.map_or(&case.answer, |at| &answers[at]);
            *answer.lock().unwrap() = http(gives);
            asked.lock().unwrap().clear();
            heard.lock().unwrap().clear();
            let mailer = local(&envs[case.env], &url, &relay);
            let msg = match case.msg.as_u64() {
                Some(0) => &short,
                Some(1) => &pair,
                Some(_) => &many,
                None => &case.msg,
            };
            let key = case.key.as_deref().unwrap_or("k/1");
            let result = match case.op.as_str() {
                "send" => value!(mailer.send(&message(msg)).await),
                "once" => {
                    let got = mailer.send_once(&message(msg), key, case.after).await;
                    let outcome = match got.outcome {
                        OnceOutcome::Sent => "sent",
                        OnceOutcome::Refused => "refused",
                        OnceOutcome::Unknown => "unknown",
                    };
                    value!({ "outcome": outcome, "stopRun": got.stop_run, "name": got.name, "retryAfterMs": got.retry_after_ms })
                }
                _ => {
                    let all: Vec<_> = msg.as_array().unwrap().iter().map(message).collect();
                    let got = mailer.send_batch(&all, key).await;
                    value!({ "ok": got.ok, "retryable": got.retryable, "retryAfterMs": got.retry_after_ms, "error": got.error })
                }
            };
            // An error whose name is no text (`undefined`, or a number) is `None` here.
            let mut expected = case.result.clone();
            for (op, name) in [("once", "name"), ("batch", "error")] {
                if case.op == op && !expected[name].is_string() {
                    expected[name] = Value::Null;
                }
            }
            // 2000.0 and 2000 are one number.
            let result = json::parse(&json::stringify(&result).unwrap()).unwrap();
            assert_eq!(result, expected, "{line}");

            let asked = asked.lock().unwrap().clone();
            match &case.asked {
                Value::Object(expected) => check_question(&asked, expected),
                other => assert_eq!(asked.len(), usize::from(*other == true), "{line}"),
            }
            assert_eq!(heard_from(&heard).is_some(), case.mail.is_some(), "{line}");
            if let Some(mail) = &case.mail {
                let from = &mailer.smtp.as_ref().unwrap().1;
                let header = from.named(message(msg).from_name.as_deref());
                assert_eq!(Some(header), text(mail, "from"));
                fallen += 1;
            }
        }
        assert!(lines.len() > 200 && fallen > 30, "{fallen}");
    }

    fn check_question(asked: &[String], expected: &Map<String, Value>) {
        let [asked] = asked else {
            unreachable!("{} questions", asked.len());
        };
        let (head, body) = asked.split_once("\r\n\r\n").unwrap();
        let path = expected["url"].as_str().unwrap();
        let path = path.strip_prefix(RESEND).unwrap();
        assert!(
            head.starts_with(&format!("POST {path} HTTP/1.1\r\n")),
            "{head}"
        );
        let names =
            |name: &str| !["host", "accept", "accept-encoding", "content-length"].contains(&name);
        let mut headers: Vec<(&str, &str)> = head
            .lines()
            .skip(1)
            .map(|line| line.split_once(": ").unwrap())
            .filter(|(name, _)| names(name))
            .collect();
        headers.sort_unstable();
        let mut wanted: Vec<(&str, &str)> = expected["headers"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str().unwrap()))
            .collect();
        wanted.sort_unstable();
        assert_eq!(headers, wanted);
        // Half an emoji goes out as U+FFFD, which is what its receiver makes of it today.
        let wanted = expected["body"].as_str().unwrap();
        assert_eq!(body, wanted.replace("\\ud83d", "\u{fffd}"));
    }

    #[tokio::test]
    async fn an_answer_that_does_not_come_is_not_waited_for() {
        let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", silent.local_addr().unwrap());
        let (relay, heard) = server(Script::default()).await;
        let key = value!({ "RESEND_API_KEY": "re_test" });
        let mut mailer = local(&key, &url, &relay);
        mailer.patience = Duration::from_millis(50);
        let mail = message(&value!({ "to": "u@example.com", "subject": "s", "html": "h" }));
        assert!(!mailer.send(&mail).await);
        let once = mailer.send_once(&mail, "k", false).await;
        assert_eq!(
            (once.outcome, once.name.as_deref()),
            (OnceOutcome::Unknown, Some("network"))
        );
        mailer.smtp = Some((Arc::new(relay), Sender::new("no-reply@eno.vn")));
        assert!(mailer.send(&mail).await);
        assert_eq!(heard_from(&heard).as_deref(), Some("no-reply@eno.vn"));
        // A key that cannot be a header: nothing was sent, but only a throw in TypeScript too.
        let batch = mailer.send_batch(&[mail], "a\nb").await;
        assert_eq!(
            (batch.error.as_deref(), batch.retryable),
            (Some("network"), true)
        );
    }

    #[test]
    fn the_port_decides_how_the_connection_is_encrypted() {
        for (port, expected, implicit_tls) in [
            (None, Some(465), true),
            (Some("465"), Some(465), true),
            (Some(" 587 "), Some(587), false),
            (Some("x"), Some(587), false),
            (Some("0"), Some(587), false),
            (Some("2525"), Some(2525), false),
            (Some("70000"), None, false),
            (Some("-1"), None, false),
        ] {
            let mut env = vec![
                ("MAIL_SMTP_HOST", "mx.eno.vn"),
                ("MAIL_SMTP_USER", "a@eno.vn"),
                ("MAIL_SMTP_PASS", "pw"),
            ];
            env.extend(port.map(|port| ("MAIL_SMTP_PORT", port)));
            let env = env.into_iter().map(|(k, v)| (k.to_owned(), v.to_owned()));
            let (relay, _) = our_server(&Config::new(env), "eno.vn").unwrap();
            assert_eq!(
                (relay.port, relay.implicit_tls),
                (expected, implicit_tls),
                "{port:?}"
            );
        }
    }

    #[test]
    fn a_log_line_holds_no_address() {
        for (address, masked) in [
            ("teacher@example.com", "t…r@example.com"),
            ("a@example.com", "*@example.com"),
            ("a@b@example.com", "a…b@example.com"),
            ("@example.com", "***"),
            ("nobody", "***"),
            ("", "***"),
        ] {
            assert_eq!(mask_email(address), masked);
        }
        assert_eq!(
            masked("Invalid `to`: teacher@example.com given"),
            "Invalid `to`: t…r@example.com given"
        );
        let mail = message(&value!({ "to": "u@example.com", "subject": "s", "html": "h" }));
        assert_eq!(format!("{mail:?}"), "MailMessage");
    }

    #[tokio::test]
    async fn the_settings_of_the_service_are_used() {
        let (url, asked, answer) = resend().await;
        let given = value!({ "status": 200, "headers": {}, "body": r#"{"id":"1"}"# });
        *answer.lock().unwrap() = http(&given);
        let nowhere = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
        let set = value!({ "RESEND_API_KEY": "re_test", "RESEND_BASE_URL": url, "MAIL_FROM": "Us <a@eno.vn>" });
        let on = Cx {
            db: Db::open(&nowhere).unwrap(),
            fetch: Fetch::inside(HangUp::Fails, &[&url]).unwrap(),
            bridge: Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
            storage: None,
            config: Arc::new(config(&set)),
        };
        let off = Cx {
            config: Arc::default(),
            ..on.clone()
        };
        let mail = message(&value!({ "to": "u@example.com", "subject": "s", "html": "h" }));
        let batch = [mail.clone()];

        assert!(!mail_enabled(&off));
        assert!(!send_mail(&off, &mail).await);
        assert_eq!(send_mail_batch(&off, &batch, "k").await.ok, [false]);
        let once = send_mail_once(&off, &mail, "k", false).await;
        assert_eq!((once.outcome, once.stop_run), (OnceOutcome::Refused, true));
        assert!(asked.lock().unwrap().is_empty());

        assert!(mail_enabled(&on));
        assert!(send_mail(&on, &mail).await);
        assert_eq!(send_mail_batch(&on, &batch, "k/2").await.ok, [true]);
        let once = send_mail_once(&on, &mail, "k/3", false).await;
        assert_eq!(once.outcome, OnceOutcome::Sent);
        let asked = asked.lock().unwrap().clone();
        let [first, second, third] = &asked[..] else {
            unreachable!("{} questions", asked.len());
        };
        assert!(first.starts_with("POST /emails HTTP/1.1\r\n"));
        assert!(!first.contains("idempotency-key"));
        assert!(second.starts_with("POST /emails/batch HTTP/1.1\r\n"));
        assert!(second.contains("idempotency-key: k/2\r\n"));
        assert!(third.starts_with("POST /emails HTTP/1.1\r\n"));
        assert!(third.contains("idempotency-key: k/3\r\n"));
        let ours = r#""from":"Us <a@eno.vn>""#;
        assert!(asked.iter().all(|one| one.contains(ours)));
    }
}
