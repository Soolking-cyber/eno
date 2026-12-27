//! What `@anthropic-ai/sdk` 1.24.0 does on the wire: `messages.create` and its errors. No route here streams or counts tokens.

use super::error_names::BY_CODE;
use super::{AiEnv, ClaudeError};
use eno_fetch::{Bounds, Call, Failure, Fetch, HangUp, Reply};
use js_compat::value::truthy;
use js_compat::{json as js_json, number, text};
use serde_json::Value;
use std::time::Duration;
use tokio::time::{Instant, timeout};

pub(super) const MESSAGES: &str = "/v1/messages";
const DEFAULT_BASE: &str = "https://api.anthropic.com";
/// Chosen: the largest answer read. 64,000 tokens are far below it.
const MOST_BYTES: usize = 32 << 20;
/// Chosen: the longest a whole answer may take when the limit of the call is shorter. The SDK sets no such limit.
const REPLY_LIMIT: Duration = Duration::from_secs(3600);
/// The Anthropic client. Its `Debug` prints neither the key nor a header.
pub struct ClaudeHttp {
    fetch: Fetch,
    base: String,
    key: String,
    headers: Vec<(String, String)>,
}

impl std::fmt::Debug for ClaudeHttp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClaudeHttp")
    }
}

fn error(name: &'static str, message: impl Into<String>) -> ClaudeError {
    ClaudeError {
        name,
        status: None,
        message: message.into(),
    }
}

fn broke(failure: Failure) -> ClaudeError {
    match failure {
        Failure::Timeout => error(
            "APIConnectionTimeoutError",
            "Timed out reading the response body.",
        ),
        _ => error("APIConnectionError", "Connection error."),
    }
}

impl ClaudeHttp {
    /// `None` without `ANTHROPIC_API_KEY`.
    #[must_use]
    pub fn from_env(env: &AiEnv) -> Option<Self> {
        let read = |name: &str| env.get(name).map(text::trim).filter(|v| !v.is_empty());
        let key = read("ANTHROPIC_API_KEY")?.to_owned();
        let base = read("ANTHROPIC_BASE_URL")
            .unwrap_or(DEFAULT_BASE)
            .to_owned();
        let headers = read("ANTHROPIC_CUSTOM_HEADERS")
            .into_iter()
            .flat_map(|lines| lines.split('\n'))
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (text::trim(name).to_owned(), text::trim(value).to_owned()))
            .collect();
        // Another address than Anthropic's comes from our own configuration.
        let fetch = if base == DEFAULT_BASE {
            Fetch::public()
        } else {
            Fetch::inside(HangUp::Fails)
        };
        match fetch {
            Ok(fetch) => Some(Self {
                fetch,
                base,
                key,
                headers,
            }),
            Err(why) => {
                tracing::error!("[ai] no client for Claude: {why}");
                None
            }
        }
    }

    fn url(&self, path: &str) -> String {
        format!(
            "{}{path}",
            self.base.strip_suffix('/').unwrap_or(&self.base)
        )
    }

    /// `url.host` and `url.pathname`.
    fn host_and_path(&self, path: &str) -> (String, String) {
        let url = self.url(path);
        let rest = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
        match rest.find('/') {
            Some(at) => (rest[..at].to_owned(), rest[at..].to_owned()),
            None => (rest.to_owned(), "/".to_owned()),
        }
    }

    fn call(&self, path: &str, body: &Value, limit: Duration) -> Result<Call, ClaudeError> {
        let body = js_json::stringify(&js_json::as_javascript(body.clone()))
            .map_err(|e| error("TypeError", e.to_string()))?;
        let mut call = Call::post(self.url(path))
            .header("accept", "application/json")
            .agent("Anthropic/JS 1.24.0")
            .header("x-stainless-retry-count", "0")
            .header("x-stainless-timeout", &limit.as_secs().to_string())
            .header("anthropic-version", "2026-10-21")
            .bearer(&self.key)
            .body("application/json", body);
        for (name, value) in &self.headers {
            call = call.secret(name, value);
        }
        Ok(call)
    }

    /// The head of a good answer; any other status is the SDK's error.
    async fn open(
        &self,
        path: &str,
        call: Call,
        limit: Duration,
        whole: Duration,
    ) -> Result<Reply, ClaudeError> {
        let started = Instant::now();
        let (host, pathname) = self.host_and_path(path);
        let timed_out = || {
            let seconds = number::to_string(limit.as_millis() as f64 / 1000.0);
            error(
                "APIConnectionTimeoutError",
                format!("Request to {host} timed out after {seconds}s"),
            )
        };
        let sent = self.fetch.send(call, Bounds::new(whole, MOST_BYTES));
        let reply = match timeout(limit, sent).await {
            Err(_) | Ok(Err(Failure::Timeout)) => return Err(timed_out()),
            Ok(Err(failure)) => {
                // `isRetryableAiError` looks for this word: a connection that was closed without an answer is worth another attempt.
                let why = match failure {
                    Failure::Unreachable => "ECONNRESET".to_owned(),
                    other => other.to_string(),
                };
                return Err(error(
                    "APIConnectionError",
                    format!("Connection to {host} failed: {why}"),
                ));
            }
            Ok(Ok(reply)) => reply,
        };
        if reply.ok() {
            return Ok(reply);
        }
        let status = reply.status();
        let request_id = reply.header("request-id").map(str::to_owned);
        let body = match timeout(limit.saturating_sub(started.elapsed()), reply.text()).await {
            Err(_) => "Timed out reading the response body.".to_owned(),
            Ok(Err(failure)) => broke(failure).message,
            Ok(Ok(body)) => body,
        };
        let parsed = js_json::parse(&body).ok();
        let plain = (!truthy(parsed.as_ref())).then_some(body.as_str());
        Err(ClaudeError {
            name: status_name(status, parsed.as_ref()),
            status: Some(status),
            message: make_message(
                Some(status),
                parsed.as_ref(),
                plain,
                request_id.as_deref(),
                &pathname,
            ),
        })
    }

    /// `messages.create`: one limit for head and body. `Null` is an empty answer (`undefined`, or the `null` of a 204).
    pub(super) async fn ask(
        &self,
        path: &str,
        body: &Value,
        limit: Result<Duration, &'static str>,
    ) -> Result<Value, ClaudeError> {
        let limit = limit.map_err(|why| error("AnthropicError", why))?;
        let call = self.call(path, body, limit)?;
        let started = Instant::now();
        let reply = self.open(path, call, limit, limit.max(REPLY_LIMIT)).await?;
        if reply.status() == 204 {
            return Ok(Value::Null);
        }
        let kind = reply.header("content-type").unwrap_or_default();
        let kind = text::trim(kind.split(';').next().unwrap_or_default());
        let is_json = kind.contains("application/json") || kind.ends_with("+json");
        if is_json && reply.header("content-length") == Some("0") {
            return Ok(Value::Null);
        }
        let left = limit.saturating_sub(started.elapsed());
        let answer = match timeout(left, reply.text()).await {
            Err(_) => return Err(broke(Failure::Timeout)),
            Ok(answer) => answer.map_err(broke)?,
        };
        if is_json {
            js_json::parse(&answer).map_err(|e| error("SyntaxError", e.to_string()))
        } else {
            Ok(Value::String(answer))
        }
    }
}

/// `makeStatusError`: the status with the error code first, then the status alone.
fn status_name(status: u16, body: Option<&Value>) -> &'static str {
    let code = body
        .and_then(|b| b.get("error")?.get("details")?.get("error_code")?.as_str())
        .and_then(|code| BY_CODE.iter().find(|e| e.0 == status && e.1 == code));
    if let Some((_, _, name)) = code {
        return name;
    }
    match status {
        400 => "BadRequestError",
        401 => "AuthenticationError",
        402 => "PaymentRequiredError",
        403 => "PermissionDeniedError",
        404 => "NotFoundError",
        408 => "RequestTimeoutError",
        409 => "ConflictError",
        412 => "PreconditionFailedError",
        413 => "ContentTooLargeError",
        422 => "UnprocessableEntityError",
        429 => "RateLimitError",
        431 => "RequestHeaderFieldsTooLargeError",
        499 => "ClientClosedRequestError",
        501 => "NotImplementedError",
        503 => "ServiceUnavailableError",
        504 => "GatewayTimeoutError",
        529 => "OverloadedError",
        500.. => "InternalServerError",
        _ => "APIError",
    }
}

/// `APIError.makeMessage`.
fn make_message(
    status: Option<u16>,
    body: Option<&Value>,
    message: Option<&str>,
    request_id: Option<&str>,
    pathname: &str,
) -> String {
    let get = |value: Option<&'_ Value>, name: &str| -> Option<Value> {
        value?.as_object()?.get(name).cloned()
    };
    let write = |value: &Value| js_json::stringify(value).unwrap_or_default();
    let inner = get(body, "error");
    let api = get(inner.as_ref(), "message");
    let api = api
        .as_ref()
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty());
    let own = get(body, "message").filter(|m| truthy(Some(m)));
    let msg = match (api, own, body) {
        (Some(api), _, _) => Some(api.to_owned()),
        (None, Some(Value::String(own)), _) => Some(own),
        (None, Some(own), _) => Some(write(&own)),
        (None, None, Some(body)) if truthy(Some(body)) => Some(write(body)),
        _ => message.map(str::to_owned),
    }
    .filter(|m| !m.is_empty());
    let details = get(inner.as_ref(), "details");
    let text_of = |v: Option<Value>| v.and_then(|v| v.as_str().map(str::to_owned));
    let values = [
        ("error_code", text_of(get(details.as_ref(), "error_code"))),
        (
            "request_id",
            request_id
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .or_else(|| text_of(get(body, "request_id"))),
        ),
        ("path", Some(pathname.to_owned())),
        ("type", text_of(get(inner.as_ref(), "type"))),
    ];
    let values: Vec<String> = values
        .into_iter()
        .filter_map(|(label, value)| {
            let value = value.filter(|v| !v.is_empty())?;
            Some(format!("{label}: {value}"))
        })
        .collect();
    let mut suffix = if values.is_empty() {
        String::new()
    } else {
        format!(" ({})", values.join(", "))
    };
    let more = details.as_ref().is_some_and(|d| match d {
        Value::Null => false,
        Value::Object(map) => map.keys().any(|k| k != "error_code"),
        _ => true,
    });
    if more
        && api.is_some()
        && msg.as_deref() == api
        && let Some(details) = &details
    {
        suffix.push_str("\n\n");
        suffix.push_str(&js_json::stringify_pretty(details).unwrap_or_default());
    }
    match (status, msg) {
        (Some(status), Some(msg)) => format!("{status} {msg}{suffix}"),
        (Some(status), None) => format!("{status} status code (no body){suffix}"),
        (None, Some(msg)) => format!("{msg}{suffix}"),
        (None, None) => format!("(no status code or body){suffix}"),
    }
}
