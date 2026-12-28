//! What `@anthropic-ai/sdk` 1.24.0 does on the wire: the two calls, its errors and its stream of events.

use super::error_names::BY_CODE;
use super::{AiEnv, ClaudeError};
use eno_fetch::{Bounds, Call, Failure, Fetch, HangUp, Reply};
use js_compat::value::truthy;
use js_compat::{json as js_json, number, text};
use serde_json::Value;
use std::collections::VecDeque;
use std::time::Duration;
use tokio::time::{Instant, timeout};

pub(super) const MESSAGES: &str = "/v1/messages";
pub(super) const COUNT_TOKENS: &str = "/v1/messages/count_tokens";
const DEFAULT_BASE: &str = "https://api.anthropic.com";
/// Chosen: the largest answer read. 64,000 tokens are far below it.
const MOST_BYTES: usize = 32 << 20;
/// Chosen: how long a whole stream may run. The SDK sets no such limit.
const STREAM_LIMIT: Duration = Duration::from_secs(3600);
/// The SDK's `streamIdleTimeout`.
const STREAM_IDLE: Duration = Duration::from_secs(300);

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
            Fetch::inside(HangUp::Fails, &[&base])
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

    /// `messages.create` and `messages.countTokens`: one limit for head and body. `Null` is an empty answer (`undefined`, or the `null` of a 204).
    pub(super) async fn ask(
        &self,
        path: &str,
        body: &Value,
        limit: Result<Duration, &'static str>,
    ) -> Result<Value, ClaudeError> {
        let limit = limit.map_err(|why| error("AnthropicError", why))?;
        let call = self.call(path, body, limit)?;
        let started = Instant::now();
        let reply = self
            .open(path, call, limit, limit.max(STREAM_LIMIT))
            .await?;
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

    /// `messages.stream`: the limit holds until the head of the answer.
    pub(super) async fn stream(
        &self,
        body: &Value,
        limit: Result<Duration, &'static str>,
    ) -> Result<Events, ClaudeError> {
        let limit = limit.map_err(|why| error("AnthropicError", why))?;
        let mut body = body.clone();
        if let Some(map) = body.as_object_mut() {
            map.insert("stream".into(), true.into());
        }
        let call = self
            .call(MESSAGES, &body, limit)?
            .header("x-stainless-helper-method", "stream");
        let reply = self.open(MESSAGES, call, limit, STREAM_LIMIT).await?;
        if reply.status() == 204 {
            return Err(error(
                "AnthropicError",
                "Attempted to iterate over a response with no body",
            ));
        }
        Ok(Events {
            request_id: reply.header("request-id").map(str::to_owned),
            pathname: self.host_and_path(MESSAGES).1,
            reply,
            lines: Lines::default(),
            message: None,
            late: None,
            done: false,
        })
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

#[derive(Debug, PartialEq, Eq)]
struct Sse {
    event: Option<String>,
    data: String,
}

/// The SDK's reading of server-sent events, fed with the bytes as they arrive.
#[derive(Default)]
struct Lines {
    held: Vec<u8>,
    event: Option<String>,
    data: Vec<String>,
    ready: VecDeque<Sse>,
}

impl Lines {
    fn feed(&mut self, bytes: &[u8]) {
        self.held.extend_from_slice(bytes);
        let held = std::mem::take(&mut self.held);
        let mut start = 0;
        let mut at = 0;
        while at < held.len() {
            match held[at] {
                b'\n' => self.line(&held[start..at]),
                // The `\n` of a pair may still be on its way.
                b'\r' if at + 1 == held.len() => break,
                b'\r' => {
                    self.line(&held[start..at]);
                    if held[at + 1] == b'\n' {
                        at += 1;
                    }
                }
                _ => {
                    at += 1;
                    continue;
                }
            }
            at += 1;
            start = at;
        }
        self.held = held[start..].to_vec();
    }

    fn end(&mut self) {
        let held = std::mem::take(&mut self.held);
        if !held.is_empty() {
            self.line(held.strip_suffix(b"\r").unwrap_or(&held));
        }
    }

    fn line(&mut self, line: &[u8]) {
        let line = String::from_utf8_lossy(line);
        let line = line.strip_prefix('\u{feff}').unwrap_or(&line);
        if line.is_empty() {
            if self.event.as_deref().is_none_or(str::is_empty) && self.data.is_empty() {
                return;
            }
            self.ready.push_back(Sse {
                event: self.event.take(),
                data: std::mem::take(&mut self.data).join("\n"),
            });
            return;
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => self.event = Some(value.to_owned()),
            "data" => self.data.push(value.to_owned()),
            _ => {}
        }
    }
}

/// The events of one streamed answer, checked as `MessageStream` checks their order.
pub(super) struct Events {
    reply: Reply,
    lines: Lines,
    request_id: Option<String>,
    pathname: String,
    message: Option<Message>,
    /// The error the last event ends the stream with: the SDK hands that event on first.
    late: Option<ClaudeError>,
    done: bool,
}

/// What the order of the events is checked against: the parts of the SDK's message so far.
struct Message {
    usage: bool,
    /// Whether there is a block a delta can belong to; `None` without a list of blocks.
    open: Option<bool>,
}

fn lacks(what: &str) -> ClaudeError {
    error(
        "AnthropicError",
        format!("a stream event without its {what}"),
    )
}

fn has(value: &Value, name: &str) -> bool {
    value.get(name).is_some_and(|v| !v.is_null())
}

impl Events {
    pub(super) async fn next(&mut self) -> Result<Option<Value>, ClaudeError> {
        if let Some(late) = self.late.take() {
            self.stop();
            return Err(late);
        }
        loop {
            while let Some(sse) = self.lines.ready.pop_front() {
                match sse.event.as_deref() {
                    None | Some("ping") => continue,
                    Some("error") => {
                        let body = js_json::parse(&sse.data)
                            .ok()
                            .filter(|v| !v.is_null())
                            .unwrap_or_else(|| Value::String(sse.data.clone()));
                        self.stop();
                        return Err(error(
                            "APIError",
                            make_message(
                                None,
                                Some(&body),
                                None,
                                self.request_id.as_deref(),
                                &self.pathname,
                            ),
                        ));
                    }
                    Some(_) if sse.data.is_empty() => continue,
                    Some(_) => {}
                }
                let event = match js_json::parse(&sse.data) {
                    Ok(event) => event,
                    Err(e) => {
                        self.stop();
                        return Err(error("AnthropicError", e.to_string()));
                    }
                };
                match self.accept(&event) {
                    Ok(late) => self.late = late,
                    Err(e) => {
                        self.stop();
                        return Err(e);
                    }
                }
                return Ok(Some(event));
            }
            if self.done {
                return Ok(None);
            }
            match self.reply.chunk(STREAM_IDLE).await {
                Ok(Some(bytes)) => self.lines.feed(&bytes),
                Ok(None) => {
                    self.lines.end();
                    if self.lines.ready.is_empty() {
                        self.done = true;
                        match &self.message {
                            None => {
                                return Err(error(
                                    "AnthropicError",
                                    "request ended without sending any chunks",
                                ));
                            }
                            Some(Message { open: None, .. }) => return Err(lacks("content")),
                            Some(_) => {}
                        }
                    } else {
                        // The end is seen again, with nothing left, after these.
                        continue;
                    }
                }
                Err(failure) => {
                    self.stop();
                    return Err(broke(failure));
                }
            }
        }
    }

    /// `#accumulateMessage` and `#addStreamEvent`: `Err` where the event is not handed on, an error inside `Ok` where it still is.
    fn accept(&mut self, event: &Value) -> Result<Option<ClaudeError>, ClaudeError> {
        if event.is_null() {
            return Err(lacks("data"));
        }
        let kind = event
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if kind == "message_start" {
            if self.message.is_some() {
                return Err(error(
                    "AnthropicError",
                    "Unexpected event order, got message_start before receiving \"message_stop\"",
                ));
            }
            self.message = event
                .get("message")
                .filter(|m| truthy(Some(m)))
                .map(|message| Message {
                    usage: message.get("usage").is_some_and(Value::is_object),
                    open: message
                        .get("content")
                        .and_then(Value::as_array)
                        .map(|blocks| blocks.last().is_some_and(|b| !b.is_null())),
                });
            return Ok(None);
        }
        let without_delta =
            matches!(kind, "message_delta" | "content_block_delta") && !has(event, "delta");
        let Some(message) = &mut self.message else {
            // Not checked by the SDK: it is `claude-first.ts` that reads the delta.
            return if without_delta {
                Err(ClaudeError {
                    name: "TypeError",
                    ..lacks("delta")
                })
            } else {
                Ok(None)
            };
        };
        if without_delta {
            return Err(lacks("delta"));
        }
        match (kind, message.open) {
            ("message_delta", _) if !message.usage || !has(event, "usage") => Err(lacks("usage")),
            (
                "content_block_start"
                | "content_block_delta"
                | "content_block_stop"
                | "message_stop",
                None,
            ) => Err(lacks("content")),
            ("content_block_start", _) => {
                message.open = Some(true);
                Ok(None)
            }
            ("content_block_delta", Some(false)) => {
                let delta = event.get("delta").and_then(|d| d.get("type")?.as_str());
                let known = matches!(
                    delta,
                    Some(
                        "text_delta"
                            | "citations_delta"
                            | "input_json_delta"
                            | "thinking_delta"
                            | "signature_delta"
                    )
                );
                Ok(known.then(|| lacks("content block")))
            }
            _ => Ok(None),
        }
    }

    fn stop(&mut self) {
        self.done = true;
        self.lines.ready.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pieces the network cuts a stream into must not show.
    #[test]
    fn a_stream_cut_anywhere_reads_the_same() {
        let text = "event: a\r\ndata: {\"x\":\"é😀\"}\r\n\r\n\u{feff}event:b\rdata:1\rdata:  2\r\r:c\n\ndata\nevent: c\n\nevent: lost\ndata: 1";
        let read = |step: usize| {
            let mut lines = Lines::default();
            for piece in text.as_bytes().chunks(step) {
                lines.feed(piece);
            }
            lines.end();
            Vec::from(lines.ready)
        };
        let whole = read(text.len());
        let sse = |event: &str, data: &str| Sse {
            event: Some(event.to_owned()),
            data: data.to_owned(),
        };
        assert_eq!(
            whole,
            [sse("a", "{\"x\":\"é😀\"}"), sse("b", "1\n 2"), sse("c", "")]
        );
        for step in 1..12 {
            assert_eq!(read(step), whole, "{step}");
        }
    }

    /// `if (text)` at the end: a lone `\r` closes the event.
    #[test]
    fn a_last_lone_return_dispatches() {
        let mut lines = Lines::default();
        lines.feed(b"data: 1\n\r");
        assert!(lines.ready.is_empty());
        lines.end();
        assert_eq!(lines.ready.len(), 1);
    }
}
