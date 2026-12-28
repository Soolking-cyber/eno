//! The calls themselves: addresses, the service account's token, time limits, retries, answers and errors.

use super::body::{self, error};
use crate::claude_first::{
    CallOpts, Candidate, GeminiApi, GeminiError, GenRequest, GenResponse, Usage,
};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use axum::http::StatusCode;
#[cfg(test)]
use eno_fetch::HangUp;
use eno_fetch::{Bounds, Call, Failure, Fetch, Reply};
use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream};
use js_compat::{base64, json as js_json, text};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::{Instant, sleep, timeout, timeout_at};
use tokio_util::sync::CancellationToken;

const DEVELOPER: &str = "https://generativelanguage.googleapis.com";
pub(super) const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const SCOPE: &str = "https://www.googleapis.com/auth/cloud-platform";
const GRANT: &str = "urn:ietf:params:oauth:grant-type:jwt-bearer";
const AGENT: &str = "google-genai-sdk/3.12.0";
/// Decision 50's limit of the Gemini backup, for every call that names none (the SDK has none).
const DEFAULT_LIMIT: Duration = Duration::from_secs(45);
/// Chosen, as for Claude: how long a stream without a limit of its own may run, and how long it may be silent.
const STREAM_LIMIT: Duration = Duration::from_secs(3600);
const STREAM_IDLE: Duration = Duration::from_secs(300);
/// Chosen: the largest answer read.
const MOST_BYTES: usize = 32 << 20;
/// `DEFAULT_RETRY_ATTEMPTS` and `DEFAULT_RETRY_HTTP_STATUS_CODES` of the SDK.
const ATTEMPTS: u64 = 5;
const RETRIED: [u16; 7] = [408, 429, 500, 502, 503, 504, 529];
/// `eagerRefreshThresholdMillis` of `google-auth-library`: a token is renewed this long before its end.
const EARLY: Duration = Duration::from_secs(300);

/// `https://…` of Vertex for a location.
pub(super) fn vertex_host(location: &str) -> String {
    match location {
        "global" => "https://aiplatform.googleapis.com".to_owned(),
        // The multi-regions.
        "us" | "eu" => format!("https://aiplatform.{location}.rep.googleapis.com"),
        _ => format!("https://{location}-aiplatform.googleapis.com"),
    }
}

enum Auth {
    Key(String),
    Account {
        /// `client_email` and `private_key`; a missing one fails the first call, as in the SDK.
        email: Option<String>,
        key: Option<String>,
        token_url: String,
        held: Mutex<Option<(String, Instant)>>,
    },
}

/// One Gemini client. Its `Debug` prints neither a key nor an account.
pub struct GeminiHttp {
    fetch: Fetch,
    /// Everything before the model's path, without a slash at the end.
    base: String,
    vertex: bool,
    auth: Auth,
}

impl std::fmt::Debug for GeminiHttp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.vertex {
            "GeminiHttp(vertex)"
        } else {
            "GeminiHttp(key)"
        })
    }
}

fn public() -> Option<Fetch> {
    Fetch::public()
        .inspect_err(|why| tracing::error!("[gemini] client init failed: {why}"))
        .ok()
}

fn aborted() -> GeminiError {
    GeminiError {
        name: "AbortError".to_owned(),
        status: None,
        message: "The operation was aborted.".to_owned(),
    }
}

/// What Bun's `fetch` throws.
fn broke(failure: Failure) -> GeminiError {
    match failure {
        Failure::Timeout => aborted(),
        _ => error("Unable to connect. Is the computer able to access the url?"),
    }
}

fn not_json(why: impl std::fmt::Display) -> GeminiError {
    GeminiError {
        name: "SyntaxError".to_owned(),
        status: None,
        message: why.to_string(),
    }
}

fn api_error(status: u16, message: String) -> GeminiError {
    GeminiError {
        name: "ApiError".to_owned(),
        status: Some(status),
        message,
    }
}

/// `throwErrorIfNotOK`.
async fn status_error(reply: Reply) -> GeminiError {
    let status = reply.status();
    let json_kind = reply
        .header("content-type")
        .is_some_and(|k| k.contains("application/json"));
    let body = match reply.text().await {
        Ok(body) => body,
        Err(failure) => return broke(failure),
    };
    let body = if json_kind {
        match js_json::parse(&body) {
            Ok(body) => body,
            Err(e) => return not_json(e),
        }
    } else {
        let reason = StatusCode::from_u16(status)
            .ok()
            .and_then(|s| s.canonical_reason())
            .unwrap_or_default();
        json!({ "error": { "message": body, "code": status, "status": reason } })
    };
    let message = js_json::stringify(&body).unwrap_or_default();
    if (400..600).contains(&status) {
        api_error(status, message)
    } else {
        error(message)
    }
}

/// `config.httpOptions.timeout` in ms, if it is one.
fn limit_of(req: &GenRequest) -> Option<Duration> {
    let ms = req.config.get("httpOptions")?.get("timeout")?.as_f64()?;
    Duration::try_from_secs_f64(ms / 1000.0)
        .ok()
        .filter(|d| !d.is_zero())
}

/// `retryOptions` as `p-retry` reads them: how often to ask, and the pause before the next time.
struct Retry {
    attempts: u64,
    first: f64,
    most: f64,
}

fn retry_of(req: &GenRequest) -> Retry {
    let options = req
        .config
        .get("httpOptions")
        .and_then(|h| h.get("retryOptions"))
        .filter(|o| o.is_object());
    let seconds = |name: &str, or: f64| options.and_then(|o| o.get(name)?.as_f64()).unwrap_or(or);
    let attempts = options.map_or(1, |o| {
        o.get("attempts")
            .and_then(Value::as_u64)
            .unwrap_or(ATTEMPTS)
    });
    let first = (seconds("initialDelay", 1.0) * 1000.0).round();
    Retry {
        attempts: attempts.max(1),
        first,
        most: (seconds("maxDelay", 60.0) * 1000.0).round().max(first),
    }
}

impl Retry {
    /// Between one and two times `first * 2^done`, at most `most`.
    fn pause(&self, done: u64) -> Duration {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let random = 1.0 + f64::from(nanos % 1000) / 1000.0;
        let factor = 2_f64.powi(i32::try_from(done).unwrap_or(i32::MAX));
        let ms = (random * self.first.max(1.0) * factor)
            .round()
            .min(self.most);
        Duration::try_from_secs_f64(ms / 1000.0).unwrap_or(DEFAULT_LIMIT)
    }
}

/// The DER of a PEM private key.
fn der(pem: &str) -> Vec<u8> {
    let inner: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    base64::decode_lenient(&inner)
}

/// The signed request for a token: RS256 over the claims of `google-auth-library`.
pub(super) fn assertion(email: &str, pem: &str, now: u64) -> Result<String, GeminiError> {
    let der = der(pem);
    let pair = RsaKeyPair::from_pkcs8(&der)
        .or_else(|_| RsaKeyPair::from_der(&der))
        .map_err(|_| error("error:1E08010C:DECODER routines::unsupported"))?;
    let claims = json!({
        "iss": email, "scope": SCOPE, "aud": TOKEN_URL,
        "exp": now.saturating_add(3600), "iat": now,
    });
    let claims = js_json::stringify(&claims).map_err(not_json)?;
    let signed = format!(
        "{}.{}",
        base64::encode_url(br#"{"alg":"RS256"}"#),
        base64::encode_url(claims.as_bytes())
    );
    let mut signature = vec![0; pair.public_modulus_len()];
    pair.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        signed.as_bytes(),
        &mut signature,
    )
    .map_err(|_| error("the request for a token could not be signed"))?;
    Ok(format!("{signed}.{}", base64::encode_url(&signature)))
}

impl GeminiHttp {
    /// The Developer API, `v1beta`.
    pub(super) fn developer(key: &str) -> Option<Self> {
        Some(Self {
            fetch: public()?,
            base: format!("{DEVELOPER}/v1beta"),
            vertex: false,
            auth: Auth::Key(key.to_owned()),
        })
    }

    /// Vertex AI, `v1beta1`, as this service account.
    pub(super) fn vertex(project: &str, location: &str, credentials: &Value) -> Option<Self> {
        let read = |name: &str| {
            credentials
                .get(name)
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        Some(Self {
            fetch: public()?,
            base: format!(
                "{}/v1beta1/projects/{project}/locations/{location}",
                vertex_host(location)
            ),
            vertex: true,
            auth: Auth::Account {
                email: read("client_email"),
                key: read("private_key"),
                token_url: TOKEN_URL.to_owned(),
                held: Mutex::new(None),
            },
        })
    }

    /// The same client against a server of this machine.
    #[cfg(test)]
    pub(super) fn at(mut self, origin: &str) -> Option<Self> {
        let path = self.base.split_once("://")?.1;
        let path = path.find('/').map(|at| &path[at..])?.to_owned();
        self.base = format!("{origin}{path}");
        self.fetch = Fetch::inside(HangUp::Fails, &[origin]).ok()?;
        if let Auth::Account { token_url, .. } = &mut self.auth {
            *token_url = format!("{origin}/token");
        }
        Some(self)
    }

    #[cfg(test)]
    pub(super) fn base(&self) -> &str {
        &self.base
    }

    /// The bearer token, asked for once and kept until shortly before its end. ⚠️ Two calls that find none may both ask.
    async fn token(&self) -> Result<Option<String>, GeminiError> {
        let Auth::Account {
            email,
            key,
            token_url,
            held,
        } = &self.auth
        else {
            return Ok(None);
        };
        let kept = held.lock().ok().and_then(|held| held.clone());
        if let Some((token, until)) = kept
            && Instant::now() < until
        {
            return Ok(Some(token));
        }
        let email = email.as_deref().ok_or_else(|| {
            error("The incoming JSON object does not contain a client_email field")
        })?;
        let key = key.as_deref().ok_or_else(|| {
            error("The incoming JSON object does not contain a private_key field")
        })?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let signed = assertion(email, key, now)?;
        let call = Call::post(token_url.clone())
            .header("accept", "application/json")
            .form(&[("grant_type", GRANT), ("assertion", &signed)]);
        let sent = self
            .fetch
            .send(call, Bounds::new(DEFAULT_LIMIT, MOST_BYTES));
        let reply = sent.await.map_err(broke)?;
        let (status, ok) = (reply.status(), reply.ok());
        let body = reply.text().await.map_err(broke)?;
        let answer = js_json::parse(&body).ok();
        let field = |name: &str| answer.as_ref()?.get(name)?.as_str();
        if !ok {
            let message = match (field("error"), field("error_description")) {
                (Some(e), Some(why)) => format!("{e}: {why}"),
                (Some(e), None) => e.to_owned(),
                _ => body.clone(),
            };
            return Err(GeminiError {
                name: "Error".to_owned(),
                status: Some(status),
                message,
            });
        }
        let token = field("access_token")
            .ok_or_else(|| error("the token endpoint answered without a token"))?
            .to_owned();
        let seconds = answer
            .as_ref()
            .and_then(|a| a.get("expires_in")?.as_u64())
            .unwrap_or(0);
        let until = Instant::now() + Duration::from_secs(seconds).saturating_sub(EARLY);
        if let Ok(mut held) = held.lock() {
            *held = Some((token.clone(), until));
        }
        Ok(Some(token))
    }

    /// One `apiCall` of the SDK: the answer's head, asked again as `retryOptions` says. `whole` bounds each attempt with its body.
    async fn open(
        &self,
        path: &str,
        body: &Value,
        req: &GenRequest,
        whole: Duration,
    ) -> Result<Reply, GeminiError> {
        let text = js_json::stringify(&js_json::as_javascript(body.clone())).map_err(not_json)?;
        let limit = limit_of(req);
        // The token is part of the wait: without this a token service that hangs holds the visitor past the call's own limit.
        let token = timeout(limit.unwrap_or(DEFAULT_LIMIT), self.token()).await;
        let token = token.map_err(|_| aborted())??;
        let retry = retry_of(req);
        let mut done = 0;
        loop {
            let mut call = Call::post(format!("{}/{path}", self.base))
                .agent(AGENT)
                .header("x-goog-api-client", AGENT)
                .body("application/json", text.clone());
            if let Some(limit) = limit {
                let seconds = limit.as_millis().div_ceil(1000);
                call = call.header("x-server-timeout", &seconds.to_string());
            }
            call = match (&self.auth, &token) {
                (Auth::Key(key), _) => call.secret("x-goog-api-key", key),
                (Auth::Account { .. }, Some(token)) => call.bearer(token),
                (Auth::Account { .. }, None) => call,
            };
            let sent = self.fetch.send(call, Bounds::new(whole, MOST_BYTES));
            let (failed, again) = match timeout(limit.unwrap_or(DEFAULT_LIMIT), sent).await {
                Err(_) => (aborted(), true),
                Ok(Err(failure)) => (broke(failure), true),
                Ok(Ok(reply)) if reply.ok() => return Ok(reply),
                Ok(Ok(reply)) => {
                    let again = RETRIED.contains(&reply.status());
                    // A stream may run for an hour; the text of an error may not.
                    let read = timeout(limit.unwrap_or(DEFAULT_LIMIT), status_error(reply)).await;
                    (read.unwrap_or_else(|_| aborted()), again)
                }
            };
            done += 1;
            if !again || done >= retry.attempts {
                return Err(failed);
            }
            sleep(retry.pause(done - 1)).await;
        }
    }

    async fn ask(&self, path: &str, body: &Value, req: &GenRequest) -> Result<Value, GeminiError> {
        let whole = limit_of(req).unwrap_or(DEFAULT_LIMIT);
        let reply = self.open(path, body, req, whole).await?;
        let answer = reply.text().await.map_err(broke)?;
        js_json::parse(&answer).map_err(not_json)
    }

    fn path(&self, req: &GenRequest, method: &str) -> Result<String, GeminiError> {
        let model = body::model_path(self.vertex, &req.model)?;
        Ok(format!("{model}:{method}"))
    }

    async fn generate(&self, req: &GenRequest) -> Result<GenResponse, GeminiError> {
        let path = self.path(req, "generateContent")?;
        let answer = self.ask(&path, &body::generate(req)?, req).await?;
        Ok(response(&answer))
    }

    async fn stream(
        &self,
        req: &GenRequest,
        o: &CallOpts,
    ) -> Result<BoxStream<'static, Result<GenResponse, GeminiError>>, GeminiError> {
        let path = self.path(req, "streamGenerateContent")?;
        let path = format!("{path}?alt=sse");
        let whole = limit_of(req).unwrap_or(STREAM_LIMIT);
        let deadline = Instant::now() + whole;
        let reply = self.open(&path, &body::generate(req)?, req, whole).await?;
        let state = Streaming {
            reply,
            deadline,
            events: Events::default(),
            done: false,
            cancel: o.cancel.clone(),
        };
        Ok(Box::pin(stream::unfold(state, |mut state| async move {
            let chunk = state.next().await?;
            Some((chunk, state))
        })))
    }

    async fn count(&self, req: &GenRequest) -> Result<Option<i64>, GeminiError> {
        let path = self.path(req, "countTokens")?;
        let body = body::count(self.vertex, req)?;
        let answer = self.ask(&path, &body, req).await?;
        Ok(answer.get("totalTokens").and_then(Value::as_i64))
    }
}

/// The answer's parts the app reads; `text` is the SDK's getter.
fn response(answer: &Value) -> GenResponse {
    let candidates: Vec<Candidate> = answer
        .get("candidates")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|c| Candidate {
            content: c.get("content").filter(|v| !v.is_null()).cloned(),
            finish_reason: c
                .get("finishReason")
                .and_then(Value::as_str)
                .map(str::to_owned),
            index: c.get("index").and_then(Value::as_i64),
        })
        .collect();
    let text = candidates
        .first()
        .and_then(|c| c.content.as_ref()?.get("parts")?.as_array())
        .into_iter()
        .flatten()
        .filter(|p| p.get("thought") != Some(&Value::Bool(true)))
        .filter_map(|p| p.get("text")?.as_str())
        .collect();
    let usage_metadata = answer
        .get("usageMetadata")
        .and_then(|u| serde_json::from_value::<Usage>(u.clone()).ok());
    GenResponse {
        text,
        candidates,
        usage_metadata,
        model_version: answer
            .get("modelVersion")
            .and_then(Value::as_str)
            .map(str::to_owned),
    }
}

/// `throwIfStreamErrorChunk`: a piece that is, by itself, a JSON error.
fn chunk_error(chunk: &str) -> Option<GeminiError> {
    let value = js_json::parse(chunk).ok()?;
    let inner = value.get("error")?;
    if !inner.is_object() && !inner.is_array() {
        return None;
    }
    let code = inner.get("code")?.as_f64()?;
    if !(400.0..600.0).contains(&code) {
        return None;
    }
    let status = inner.get("status").map_or_else(
        || "undefined".to_owned(),
        |s| js_compat::value::to_text(Some(s)),
    );
    let whole = js_json::stringify(&value).unwrap_or_default();
    Some(api_error(
        code as u16,
        format!("got status: {status}. {whole}"),
    ))
}

/// `processStreamResponse`, fed with the bytes as they arrive.
#[derive(Default)]
struct Events {
    /// The bytes of a letter that is not whole yet.
    held: Vec<u8>,
    buffer: String,
    ready: VecDeque<Result<GenResponse, GeminiError>>,
}

impl Events {
    fn feed(&mut self, bytes: &[u8]) {
        self.held.extend_from_slice(bytes);
        let mut chunk = String::new();
        loop {
            match std::str::from_utf8(&self.held) {
                Ok(all) => {
                    chunk.push_str(all);
                    self.held.clear();
                    break;
                }
                Err(e) => {
                    let (good, rest) = self.held.split_at(e.valid_up_to());
                    chunk.push_str(&String::from_utf8_lossy(good));
                    let Some(bad) = e.error_len() else {
                        self.held = rest.to_vec();
                        break;
                    };
                    chunk.push(char::REPLACEMENT_CHARACTER);
                    self.held = rest.get(bad..).unwrap_or_default().to_vec();
                }
            }
        }
        if let Some(e) = chunk_error(&chunk) {
            self.ready.push_back(Err(e));
            return;
        }
        self.buffer.push_str(&chunk);
        loop {
            let first = ["\n\n", "\r\r", "\r\n\r\n"]
                .iter()
                .filter_map(|d| Some((self.buffer.find(d)?, d.len())))
                .min_by_key(|(at, _)| *at);
            let Some((at, length)) = first else {
                return;
            };
            let event: String = self.buffer.drain(..at + length).collect();
            let Some(data) = text::trim(&event).strip_prefix("data:") else {
                continue;
            };
            let data = text::trim(data);
            let next = match chunk_error(data) {
                Some(e) => Err(e),
                None => js_json::parse(data).map(|v| response(&v)).map_err(not_json),
            };
            let failed = next.is_err();
            self.ready.push_back(next);
            if failed {
                return;
            }
        }
    }

    fn end(&mut self) {
        if !text::trim(&self.buffer).is_empty() {
            self.ready
                .push_back(Err(error("Incomplete JSON segment at the end")));
        }
        self.buffer.clear();
    }
}

struct Streaming {
    reply: Reply,
    deadline: Instant,
    events: Events,
    done: bool,
    cancel: Option<CancellationToken>,
}

impl Streaming {
    async fn next(&mut self) -> Option<Result<GenResponse, GeminiError>> {
        loop {
            if let Some(next) = self.events.ready.pop_front() {
                if next.is_err() {
                    // Nothing follows an error.
                    self.events.ready.clear();
                    self.done = true;
                }
                return Some(next);
            }
            if self.done {
                return None;
            }
            // The signal ends the read only: the pieces that have arrived are still given, as in the SDK.
            let read = timeout_at(self.deadline, self.reply.chunk(STREAM_IDLE));
            let read = match &self.cancel {
                None => read.await,
                Some(cancel) => {
                    let Some(read) = cancel.run_until_cancelled(read).await else {
                        self.done = true;
                        return Some(Err(aborted()));
                    };
                    read
                }
            };
            match read {
                Ok(Ok(Some(bytes))) => self.events.feed(&bytes),
                Ok(Ok(None)) => {
                    self.done = true;
                    self.events.end();
                }
                Ok(Err(failure)) => {
                    self.done = true;
                    return Some(Err(broke(failure)));
                }
                Err(_) => {
                    self.done = true;
                    return Some(Err(aborted()));
                }
            }
        }
    }
}

/// `config.abortSignal`, until the answer is there; [`Streaming`] keeps the signal for the pieces after it.
async fn abortable<T>(
    o: &CallOpts,
    work: impl Future<Output = Result<T, GeminiError>>,
) -> Result<T, GeminiError> {
    match &o.cancel {
        None => work.await,
        Some(cancel) => cancel
            .run_until_cancelled(work)
            .await
            .unwrap_or_else(|| Err(aborted())),
    }
}

impl GeminiApi for GeminiHttp {
    fn generate_content<'a>(
        &'a self,
        req: &'a GenRequest,
        o: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        Box::pin(abortable(o, self.generate(req)))
    }

    fn generate_content_stream<'a>(
        &'a self,
        req: &'a GenRequest,
        o: &'a CallOpts,
    ) -> BoxFuture<'a, Result<BoxStream<'static, Result<GenResponse, GeminiError>>, GeminiError>>
    {
        Box::pin(abortable(o, self.stream(req, o)))
    }

    fn count_tokens<'a>(
        &'a self,
        req: &'a GenRequest,
        o: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        Box::pin(abortable(o, self.count(req)))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The pieces the network cuts a stream into, as recorded; then every byte alone.
    #[test]
    fn events_as_the_sdk_reads_them() {
        let mut n = 0;
        for line in include_str!("../../tests/fixtures/gemini.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            if case["kind"] != "stream" {
                continue;
            }
            let chunks: Vec<&[u8]> = case["chunks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c.as_str().unwrap().as_bytes())
                .collect();
            let mut events = Events::default();
            chunks.iter().for_each(|c| events.feed(c));
            events.end();
            let (mut texts, mut failed) = (Vec::new(), None);
            for next in events.ready {
                match next {
                    Ok(r) => texts.push(r.text),
                    Err(e) => {
                        failed = Some(e);
                        break;
                    }
                }
            }
            assert_eq!(json!(texts), case["texts"], "{}", case["name"]);
            let err = &case["err"];
            assert_eq!(failed.is_none(), err.is_null(), "{}", case["name"]);
            if let Some(e) = failed {
                assert_eq!(e.name, err["name"].as_str().unwrap());
                assert_eq!(e.status.map(u64::from), err["status"].as_u64());
                // The words of a parse error are the engine's.
                if e.name != "SyntaxError" {
                    assert_eq!(e.message, err["message"].as_str().unwrap());
                }
            }
            n += 1;
        }
        assert_eq!(n, 9);
        let mut events = Events::default();
        for byte in
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"é😀\"}]}}]}\n\n".bytes()
        {
            events.feed(&[byte]);
        }
        assert_eq!(events.ready.pop_front().unwrap().unwrap().text, "é😀");
    }
}
