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
use js_compat::{base64, json as js_json};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::{Instant, sleep, timeout};
pub(super) const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const SCOPE: &str = "https://www.googleapis.com/auth/cloud-platform";
const GRANT: &str = "urn:ietf:params:oauth:grant-type:jwt-bearer";
const AGENT: &str = "google-genai-sdk/3.12.0";
/// Decision 50's limit of the Gemini backup, for every call that names none (the SDK has none).
const DEFAULT_LIMIT: Duration = Duration::from_secs(45);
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

struct Account {
    /// `client_email` and `private_key`; a missing one fails the first call, as in the SDK.
    email: Option<String>,
    key: Option<String>,
    token_url: String,
    held: Mutex<Option<(String, Instant)>>,
}

/// One Gemini client. Its `Debug` prints neither a key nor an account.
pub struct GeminiHttp {
    fetch: Fetch,
    /// Everything before the model's path, without a slash at the end.
    base: String,
    auth: Account,
}

impl std::fmt::Debug for GeminiHttp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GeminiHttp(vertex)")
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
            auth: Account {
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
        self.fetch = Fetch::inside(HangUp::Fails).ok()?;
        self.auth.token_url = format!("{origin}/token");
        Some(self)
    }

    #[cfg(test)]
    pub(super) fn base(&self) -> &str {
        &self.base
    }

    /// The bearer token, asked for once and kept until shortly before its end. ⚠️ Two calls that find none may both ask.
    async fn token(&self) -> Result<String, GeminiError> {
        let Account {
            email,
            key,
            token_url,
            held,
        } = &self.auth;
        let kept = held.lock().ok().and_then(|held| held.clone());
        if let Some((token, until)) = kept
            && Instant::now() < until
        {
            return Ok(token);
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
        Ok(token)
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
            call = call.bearer(&token);
            let sent = self.fetch.send(call, Bounds::new(whole, MOST_BYTES));
            let (failed, again) = match timeout(limit.unwrap_or(DEFAULT_LIMIT), sent).await {
                Err(_) => (aborted(), true),
                Ok(Err(failure)) => (broke(failure), true),
                Ok(Ok(reply)) if reply.ok() => return Ok(reply),
                Ok(Ok(reply)) => {
                    let again = RETRIED.contains(&reply.status());
                    // The text of an error has the same limit as the head.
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
        let model = body::model_path(true, &req.model)?;
        Ok(format!("{model}:{method}"))
    }

    async fn generate(&self, req: &GenRequest) -> Result<GenResponse, GeminiError> {
        let path = self.path(req, "generateContent")?;
        let answer = self.ask(&path, &body::generate(req)?, req).await?;
        Ok(response(&answer))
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

/// `config.abortSignal`, until the answer is there.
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
}
