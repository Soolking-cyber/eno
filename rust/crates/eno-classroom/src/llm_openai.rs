//! `src/lib/classroom/llm-openai.ts`; unit `shared:lib/classroom#3`, note `shared-lib_classroom-3.md`.
//!
//! The tutor's and the concierge's live brain: the OpenAI Responses API, streamed. The words and the key are never logged.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

#[cfg(test)]
mod tests;

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use eno_core::cx::Config;
use eno_fetch::{Bounds, Call, Failure, Fetch, HangUp, Redirects, Reply};
use futures_util::stream::{self, BoxStream, StreamExt};
use js_compat::{json, number, text};
use serde::Serialize;
use serde_json::Value;
use tokio::time::{Instant, timeout, timeout_at};
use tokio_util::sync::CancellationToken;

const OPENAI: &str = "https://api.openai.com";
/// How long the last bytes of a finished answer may take.
const DRAIN: Duration = Duration::from_secs(2);
/// Decision 7 (TypeScript has none): the longest silence after the first word.
const IDLE: Duration = Duration::from_secs(10);
/// Chosen (TypeScript has none): how long a whole answer may run after the time for its first word, and its most bytes.
const ANSWER_LIMIT: Duration = Duration::from_secs(120);
const MOST_BYTES: usize = 8 << 20;

/// Its `Debug` does not print the key.
#[derive(Clone)]
pub struct OpenAiConfig {
    pub key: String,
    pub model: String,
    pub url: String,
    pub first_token_ms: u64,
    pub tier: String,
    /// The client that may ask `url`.
    pub fetch: Fetch,
}

impl std::fmt::Debug for OpenAiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenAiConfig")
            .field("model", &self.model)
            .field("url", &self.url)
            .field("first_token_ms", &self.first_token_ms)
            .field("tier", &self.tier)
            .finish_non_exhaustive()
    }
}

/// `OPENAI_API_KEY`, `CLASSROOM_TUTOR_MODEL`, `CLASSROOM_OPENAI_TIER`; `None` turns the OpenAI brain off. `internet`: the service's client.
///
/// Local tests only: `CLASSROOM_TUTOR_STANDIN_URL` sends the same questions to a stand-in on this machine. Any other address turns the
/// brain off rather than send the key there.
#[must_use]
pub fn open_ai_config(config: &Config, internet: &Fetch) -> Option<OpenAiConfig> {
    let read = |name: &str| config.get(name).map(text::trim).filter(|v| !v.is_empty());
    let key = read("OPENAI_API_KEY").filter(|key| looks_like_a_key(key))?;
    let model = read("CLASSROOM_TUTOR_MODEL").unwrap_or("gpt-6-luna");
    let tier = read("CLASSROOM_OPENAI_TIER").unwrap_or("priority");
    let (url, first_token_ms, fetch) = match read("CLASSROOM_TUTOR_STANDIN_URL") {
        None => (OPENAI.to_owned(), 4_000, internet.clone()),
        Some(stand_in) => {
            let Some(port) = own_port(stand_in) else {
                warn_once(stand_in);
                return None;
            };
            let url = format!("http://127.0.0.1:{port}");
            // A port that is none (99999) has no client: the one for the internet refuses the address, and the question fails as it
            // does in TypeScript.
            let fetch = Fetch::inside(HangUp::Fails, &[&url]).unwrap_or_else(|_| internet.clone());
            (url, 30_000, fetch)
        }
    };
    Some(OpenAiConfig {
        key: key.to_owned(),
        model: model.to_owned(),
        url,
        first_token_ms,
        tier: tier.to_owned(),
        fetch,
    })
}

/// `/^sk-[A-Za-z0-9_-]{20,}$/`
fn looks_like_a_key(key: &str) -> bool {
    key.strip_prefix("sk-").is_some_and(|rest| {
        rest.len() >= 20
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    })
}

/// `/^http:\/\/(?:127\.0\.0\.1|localhost):(\d{2,5})\/?$/`
fn own_port(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("http://")?;
    let port = rest
        .strip_prefix("127.0.0.1:")
        .or_else(|| rest.strip_prefix("localhost:"))?;
    let port = port.strip_suffix('/').unwrap_or(port);
    ((2..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit())).then_some(port)
}

/// One line for each refused address, not one for each question.
fn warn_once(stand_in: &str) {
    static REFUSED: Mutex<String> = Mutex::new(String::new());
    let mut refused = REFUSED.lock().unwrap_or_else(PoisonError::into_inner);
    if *refused != stand_in {
        stand_in.clone_into(&mut refused);
        tracing::warn!(
            "[classroom] CLASSROOM_TUTOR_STANDIN_URL is not this machine — the OpenAI brain is off"
        );
    }
}

#[derive(thiserror::Error, Clone, Copy, Debug, PartialEq, Eq)]
#[error("llm_{status}")]
pub struct LlmError {
    pub status: u16,
}

const fn llm(status: u16) -> LlmError {
    LlmError { status }
}

/// Its `Debug` does not print what a learner said.
#[derive(Clone)]
pub struct StreamReq {
    pub instructions: String,
    pub input: String,
    /// The model writes the properties in the order of this text, and the callers speak them in that order.
    pub schema: Box<serde_json::value::RawValue>,
    pub schema_name: &'static str,
    pub max_output_tokens: u32,
    pub cancel: Option<CancellationToken>,
    /// Instead of [`OpenAiConfig::first_token_ms`].
    pub first_token_ms: Option<u64>,
}

impl std::fmt::Debug for StreamReq {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamReq")
            .field("schema_name", &self.schema_name)
            .field("max_output_tokens", &self.max_output_tokens)
            .field("first_token_ms", &self.first_token_ms)
            .finish_non_exhaustive()
    }
}

/// One structured answer: the JSON text piece by piece as the model writes it. Nothing is asked before the first poll.
///
/// An answer that ends without its last event is a success, as in TypeScript. Dropping the stream closes the connection.
pub fn stream_json(
    cfg: &OpenAiConfig,
    req: StreamReq,
) -> BoxStream<'static, Result<String, LlmError>> {
    stream_with(cfg.clone(), req, IDLE)
}

fn stream_with(
    cfg: OpenAiConfig,
    req: StreamReq,
    idle: Duration,
) -> BoxStream<'static, Result<String, LlmError>> {
    let start = State::Ask(Box::new((cfg, req)));
    stream::try_unfold(start, move |state| async move {
        let mut answer = match state {
            State::Ask(question) => Box::new(ask(question.0, question.1).await?),
            State::Read(answer) => answer,
        };
        loop {
            while let Some(data) = answer.events.next() {
                match event(&data) {
                    Event::Delta(delta) => {
                        answer.first_word_is_here();
                        return Ok(Some((delta, State::Read(answer))));
                    }
                    Event::Completed => {
                        drain(answer.reply);
                        return Ok(None);
                    }
                    Event::Ended(status) => {
                        drain(answer.reply);
                        return Err(llm(status));
                    }
                    Event::Unreadable => return Err(llm(502)),
                    Event::Other => {}
                }
            }
            if !answer.more(idle).await? {
                return Ok(None);
            }
        }
    })
    .boxed()
}

enum State {
    Ask(Box<(OpenAiConfig, StreamReq)>),
    Read(Box<Answer>),
}

struct Answer {
    reply: Reply,
    events: Events,
    cancel: CancellationToken,
    asked: Instant,
    /// When the time for the first word is over; `None` once it is here.
    first_until: Option<Instant>,
}

#[derive(Serialize)]
struct Body<'a> {
    model: &'a str,
    instructions: &'a str,
    input: [Message<'a>; 1],
    text: Text<'a>,
    reasoning: Reasoning,
    #[serde(skip_serializing_if = "Option::is_none")]
    service_tier: Option<&'a str>,
    max_output_tokens: u32,
    store: bool,
    stream: bool,
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Serialize)]
struct Text<'a> {
    format: Format<'a>,
}

#[derive(Serialize)]
struct Format<'a> {
    r#type: &'static str,
    name: &'static str,
    strict: bool,
    schema: &'a serde_json::value::RawValue,
}

#[derive(Serialize)]
struct Reasoning {
    effort: &'static str,
}

/// Up to the head of a good answer. Whatever goes wrong before a head is 502, also a cancel and the end of the time for the first word.
async fn ask(cfg: OpenAiConfig, req: StreamReq) -> Result<Answer, LlmError> {
    let cancel = req.cancel.unwrap_or_default();
    if cancel.is_cancelled() {
        return Err(llm(504));
    }
    let asked = Instant::now();
    let first = Duration::from_millis(req.first_token_ms.unwrap_or(cfg.first_token_ms));
    let first_until = asked + first;
    let body = Body {
        model: &cfg.model,
        instructions: &req.instructions,
        input: [Message {
            role: "user",
            content: &req.input,
        }],
        text: Text {
            format: Format {
                r#type: "json_schema",
                name: req.schema_name,
                strict: true,
                schema: &req.schema,
            },
        },
        reasoning: Reasoning { effort: "none" },
        service_tier: Some(cfg.tier.as_str()).filter(|t| !t.is_empty() && *t != "default"),
        max_output_tokens: req.max_output_tokens,
        // Not kept at OpenAI beyond what the API requires: the practice notice says so.
        store: false,
        stream: true,
    };
    let call = Call::post(format!("{}/v1/responses", cfg.url))
        .bearer(&cfg.key)
        .header("accept", "text/event-stream")
        .json(&body)
        .redirects(Redirects::Fail);
    // `retried` of TypeScript belongs to a connection kept too long. This client keeps none, so there is nothing to ask again.
    let sent = cfg
        .fetch
        .send(call, Bounds::new(first + ANSWER_LIMIT, MOST_BYTES));
    let reply = match cancel
        .run_until_cancelled(timeout_at(first_until, sent))
        .await
    {
        Some(Ok(Ok(reply))) => reply,
        _ => return Err(llm(502)),
    };
    // 204 and 205 have no body to read.
    if !reply.ok() || matches!(reply.status(), 204 | 205) {
        return Err(llm(reply.status()));
    }
    Ok(Answer {
        reply,
        events: Events::default(),
        cancel,
        asked,
        first_until: Some(first_until),
    })
}

impl Answer {
    fn first_word_is_here(&mut self) {
        if self.first_until.take().is_some() {
            let ms = number::round(self.asked.elapsed().as_secs_f64() * 1000.0);
            // Both are what they are for a client that keeps no connection.
            tracing::info!(
                ms,
                newConnection = true,
                retried = false,
                "[classroom] tutor first words"
            );
        }
    }

    /// Takes in the next bytes; false at the end of the body.
    async fn more(&mut self, idle: Duration) -> Result<bool, LlmError> {
        let wait = self.first_until.map_or(idle, |until| {
            until.saturating_duration_since(Instant::now())
        });
        match self
            .cancel
            .run_until_cancelled(self.reply.chunk(wait))
            .await
        {
            None | Some(Err(Failure::Timeout)) => Err(llm(504)),
            Some(Err(_)) => Err(llm(502)),
            Some(Ok(None)) => Ok(false),
            Some(Ok(Some(bytes))) => {
                self.events.feed(&bytes);
                Ok(true)
            }
        }
    }
}

/// Reads what is left of a finished answer, so that a client that keeps connections can use this one again.
fn drain(mut reply: Reply) {
    tokio::spawn(async move {
        let rest = async { while let Ok(Some(_)) = reply.chunk(DRAIN).await {} };
        // Not at its end in time: the connection is let go.
        let _ = timeout(DRAIN, rest).await;
    });
}

/// Server-sent events as TypeScript cuts them: at `\n\n` only, each the joined `data:` lines of its block.
#[derive(Default)]
struct Events {
    held: Vec<u8>,
    /// Where the next block starts, and up to where no end of it was found.
    start: usize,
    searched: usize,
    begun: bool,
}

impl Events {
    fn feed(&mut self, bytes: &[u8]) {
        self.held.drain(..self.start);
        self.searched = self.searched.saturating_sub(self.start);
        self.start = 0;
        self.held.extend_from_slice(bytes);
    }

    /// The text of the next block that has any.
    fn next(&mut self) -> Option<String> {
        loop {
            let from = self.searched.max(self.start);
            let Some(at) = self.held[from..].windows(2).position(|w| w == b"\n\n") else {
                // The first half of the end may be here already.
                self.searched = from.max(self.held.len().saturating_sub(1));
                return None;
            };
            let end = from + at;
            let mut block = &self.held[self.start..end];
            if !self.begun {
                self.begun = true;
                block = block.strip_prefix(b"\xef\xbb\xbf").unwrap_or(block);
            }
            let block = String::from_utf8_lossy(block);
            let data: String = block
                .split('\n')
                .filter_map(|line| line.strip_prefix("data:"))
                .map(text::trim)
                .collect();
            self.start = end + 2;
            if !data.is_empty() && data != "[DONE]" {
                return Some(data);
            }
        }
    }
}

enum Event {
    Delta(String),
    Completed,
    /// The server ended the answer: the stream is over, its connection still good.
    Ended(u16),
    /// `null`, whose type TypeScript cannot read.
    Unreadable,
    Other,
}

fn event(data: &str) -> Event {
    let Ok(event) = json::parse(data) else {
        return Event::Other;
    };
    if event.is_null() {
        return Event::Unreadable;
    }
    match event.get("type").and_then(Value::as_str) {
        Some("response.output_text.delta") => match event.get("delta") {
            Some(Value::String(delta)) => Event::Delta(delta.clone()),
            _ => Event::Other,
        },
        Some("response.completed") => Event::Completed,
        Some("response.incomplete") => {
            let reason = event.pointer("/response/incomplete_details/reason");
            let too_long = reason.and_then(Value::as_str) == Some("max_output_tokens");
            Event::Ended(if too_long { 413 } else { 502 })
        }
        Some("error" | "response.failed") => Event::Ended(502),
        _ => Event::Other,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialString {
    pub text: String,
    pub complete: bool,
}

/// The value of a text field in a JSON object that is still being written: the first `"field": "` anywhere, unescaped as far as it goes.
/// `field` is a plain name.
///
/// Half of an emoji becomes U+FFFD, also at the end of a text that is not complete, where the next call may read the whole emoji.
#[must_use]
pub fn partial_string(json: &str, field: &str) -> Option<PartialString> {
    let units: Vec<u16> = value_of(json, field)?.encode_utf16().collect();
    let mut out = Vec::with_capacity(units.len());
    let mut complete = false;
    let mut at = 0;
    while let Some(&unit) = units.get(at) {
        if unit == u16::from(b'"') {
            complete = true;
            break;
        }
        if unit != u16::from(b'\\') {
            out.push(unit);
            at += 1;
            continue;
        }
        // An escape cut in half: the rest is still to come.
        let Some(&escaped) = units.get(at + 1) else {
            break;
        };
        if escaped == u16::from(b'u') {
            let Some(hex) = units.get(at + 2..at + 6) else {
                break;
            };
            out.push(from_char_code(&String::from_utf16_lossy(hex)));
            at += 6;
            continue;
        }
        out.push(match u8::try_from(escaped) {
            Ok(b'n') => 0x0a,
            Ok(b't') => 0x09,
            Ok(b'r') => 0x0d,
            Ok(b'b') => 0x08,
            Ok(b'f') => 0x0c,
            _ => escaped,
        });
        at += 2;
    }
    Some(PartialString {
        text: String::from_utf16_lossy(&out),
        complete,
    })
}

/// What follows the first match of `"field"\s*:\s*"`.
fn value_of<'a>(json: &'a str, field: &str) -> Option<&'a str> {
    let name = format!("\"{field}\"");
    let mut from = 0;
    loop {
        let at = from + json.get(from..)?.find(&name)?;
        let rest = text::trim_start(&json[at + name.len()..]);
        let value = rest
            .strip_prefix(':')
            .and_then(|rest| text::trim_start(rest).strip_prefix('"'));
        if value.is_some() {
            return value;
        }
        from = at + 1;
    }
}

/// `String.fromCharCode(parseInt(hex, 16))` of four units: `-001` is 65535, and what is no number is 0.
fn from_char_code(hex: &str) -> u16 {
    let code = number::parse_int(hex, Some(16));
    // Four units hold at most 0xffff; NaN becomes 0.
    let size = code.abs() as u16;
    if code < 0.0 {
        size.wrapping_neg()
    } else {
        size
    }
}
