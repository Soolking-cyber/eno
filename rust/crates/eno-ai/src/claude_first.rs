//! `src/lib/ai/claude-first.ts`; unit `shared:lib/ai#1`, note `shared-lib_ai-1.md`.
//!
//! Claude first, Gemini as the backup: a Gemini-shaped request is translated to the Claude Messages API, and on any Claude failure
//! the original request goes to Gemini. The Gemini client itself is `src/lib/gemini.ts`'s ([`GeminiApi`]).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

mod error_names;
mod wire;

#[cfg(test)]
mod tests;

use eno_base::gemini_model::{CLAUDE_MODEL, CLAUDE_SECOND_READER_MODEL, GEMINI_MODEL};
use eno_core::cx::Config;
use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream, StreamExt};
use js_compat::value::{to_number, to_text, truthy};
use js_compat::{base64, json as js_json, text};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

pub use wire::ClaudeHttp;

/// A call with no limit of its own: Claude's share before the Gemini backup is asked.
const CLAUDE_DEFAULT_TIMEOUT_MS: u64 = 45_000;
/// Decision 50: the backup of a call without a limit of its own.
const BACKUP_DEFAULT_TIMEOUT_MS: u64 = 45_000;
const ANSWER_SUFFIX: &str = "Answer with one JSON value only — no prose, no code fence.";
const FORMATS: [&str; 10] = [
    "date-time",
    "time",
    "date",
    "duration",
    "email",
    "hostname",
    "uri",
    "ipv4",
    "ipv6",
    "uuid",
];

/// `aiRecipient()`: who receives what a consent record covers, and where.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AiRecipient {
    pub recipient: String,
    pub location: String,
}

/// The settings the AI clients read, taken from the [`Config`] read at the start. Its `Debug` prints no value.
#[derive(Clone, Debug, Default)]
pub struct AiEnv {
    config: Arc<Config>,
}

impl AiEnv {
    #[must_use]
    pub fn new(config: Arc<Config>) -> Self {
        Self { config }
    }

    /// `process.env[name]`; an empty value is absent.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.config.get(name)
    }
}

/// `GoogleGenAI` as `getGemini()` hands it out: the Claude-first client, or the Gemini one alone without an Anthropic key.
pub type GoogleGenAI = Ai;

/// The three methods of the Gemini client that the app uses. The implementation is `src/lib/gemini.ts`'s unit; it reads the time limit
/// (`config.httpOptions.timeout`, ms) and the retry options from the request, and the abort signal from `o`.
pub trait GeminiApi: Send + Sync {
    fn generate_content<'a>(
        &'a self,
        req: &'a GenRequest,
        o: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>>;

    fn generate_content_stream<'a>(
        &'a self,
        req: &'a GenRequest,
        o: &'a CallOpts,
    ) -> BoxFuture<'a, Result<BoxStream<'static, Result<GenResponse, GeminiError>>, GeminiError>>;

    /// `totalTokens`, `None` where the answer has none.
    fn count_tokens<'a>(
        &'a self,
        req: &'a GenRequest,
        o: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>>;
}

/// What a Gemini request asked for as its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonMode {
    No,
    Schema,
    Free,
}

/// A failure of the Gemini client, as `ai-retry.ts` reads it.
#[derive(Clone, Debug)]
pub struct GeminiError {
    pub name: String,
    pub status: Option<u16>,
    pub message: String,
}

/// `usageMetadata`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Usage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_token_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidates_token_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_token_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thoughts_token_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_content_token_count: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effort {
    Low,
    Medium,
    High,
}

impl Effort {
    fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// The Gemini request, whole: the backup sends it unchanged.
#[derive(Clone, Debug)]
pub struct GenRequest {
    pub model: String,
    pub contents: Value,
    pub config: Map<String, Value>,
}

/// `config.abortSignal`.
#[derive(Clone, Debug, Default)]
pub struct CallOpts {
    pub cancel: Option<CancellationToken>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Candidate {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GenResponse {
    /// `""` where Gemini's `text` is undefined.
    pub text: String,
    pub candidates: Vec<Candidate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_metadata: Option<Usage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_version: Option<String>,
}

/// An error of the Anthropic SDK: `name` and `message` as the TypeScript app logs them.
#[derive(Clone, Debug)]
pub struct ClaudeError {
    pub name: &'static str,
    pub status: Option<u16>,
    pub message: String,
}

#[derive(Clone, Debug)]
pub enum AiError {
    Aborted,
    NeedsGemini,
    NeedsGeminiStream,
    NoBackup { why: String },
    NotConfigured,
    Claude(ClaudeError),
    Gemini(GeminiError),
}

impl AiError {
    /// `error.name`.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Aborted => "APIUserAbortError",
            Self::Claude(e) => e.name,
            Self::Gemini(e) => &e.name,
            _ => "Error",
        }
    }
}

/// `error.message`.
impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Aborted => f.write_str("Request was aborted."),
            Self::NeedsGemini => f.write_str(
                "This request needs Gemini (tools, video or another input Claude cannot read), and Gemini is not configured.",
            ),
            Self::NeedsGeminiStream => {
                f.write_str("This request needs Gemini, and Gemini is not configured.")
            }
            Self::NoBackup { why } => write!(
                f,
                "Claude could not answer ({why}) and no Gemini backup is configured."
            ),
            Self::NotConfigured => f.write_str("Gemini is not configured."),
            Self::Claude(e) => f.write_str(&e.message),
            Self::Gemini(e) => f.write_str(&e.message),
        }
    }
}

impl std::error::Error for AiError {}

fn prop<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.as_object().and_then(|map| map.get(name))
}

fn has(value: &Value, name: &str) -> bool {
    truthy(prop(value, name))
}

/// Gemini's many content shapes to Claude messages, or `None` when Claude cannot take them.
#[must_use]
pub fn to_claude_messages(c: &Value) -> Option<Vec<Value>> {
    let as_content = |c: &Value| match c {
        Value::String(s) => json!({ "role": "user", "parts": [{ "text": s }] }),
        c if has(c, "parts") => c.clone(),
        part => json!({ "role": "user", "parts": [part] }),
    };
    let list: Vec<Value> = match c {
        Value::Array(items) if items.iter().all(|c| c.is_string() || !has(c, "parts")) => {
            let parts: Vec<Value> = items
                .iter()
                .map(|c| match c {
                    Value::String(s) => json!({ "text": s }),
                    part => part.clone(),
                })
                .collect();
            vec![json!({ "role": "user", "parts": parts })]
        }
        Value::Array(items) => items.iter().map(as_content).collect(),
        Value::Null => Vec::new(),
        one => vec![as_content(one)],
    };
    let mut out: Vec<(&'static str, Vec<Value>)> = Vec::new();
    for content in &list {
        let role = match prop(content, "role").and_then(Value::as_str) {
            Some("model" | "assistant") => "assistant",
            _ => "user",
        };
        let mut blocks = Vec::new();
        for p in prop(content, "parts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if has(p, "thought") {
                continue;
            }
            let unreadable = [
                "fileData",
                "functionCall",
                "functionResponse",
                "executableCode",
                "codeExecutionResult",
                "videoMetadata",
            ];
            if unreadable.iter().any(|name| has(p, name)) {
                return None;
            }
            if let Some(t) = prop(p, "text").and_then(Value::as_str) {
                if !text::trim(t).is_empty() {
                    blocks.push(json!({ "type": "text", "text": t }));
                }
                continue;
            }
            let Some(inline) = prop(p, "inlineData").filter(|v| truthy(Some(v))) else {
                continue;
            };
            let mime = text::to_lower_case(
                prop(inline, "mimeType")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            );
            let data = prop(inline, "data")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if data.is_empty() {
                continue;
            }
            if role != "user" {
                return None;
            }
            let source = || json!({ "type": "base64", "media_type": mime, "data": data });
            match mime.as_str() {
                "image/jpeg" | "image/png" | "image/gif" | "image/webp" => {
                    blocks.push(json!({ "type": "image", "source": source() }));
                }
                "application/pdf" => {
                    blocks.push(json!({ "type": "document", "source": source() }));
                }
                m if m.starts_with("text/") => {
                    let decoded = base64::decode_lenient(data);
                    let decoded = String::from_utf8_lossy(&decoded);
                    blocks.push(json!({ "type": "text", "text": decoded }));
                }
                _ => return None,
            }
        }
        if blocks.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.0 == role => last.1.append(&mut blocks),
            _ => out.push((role, blocks)),
        }
    }
    let user = |turn: Option<&(&str, Vec<Value>)>| turn.is_some_and(|t| t.0 == "user");
    if !user(out.first()) || !user(out.last()) {
        return None;
    }
    Some(
        out.into_iter()
            .map(|(role, content)| json!({ "role": role, "content": content }))
            .collect(),
    )
}

fn system_text(instruction: Option<&Value>) -> Option<String> {
    let instruction = instruction?;
    let parts: Vec<&Value> = match instruction {
        Value::Null => return None,
        Value::String(s) => return Some(s.clone()),
        Value::Array(parts) => parts.iter().collect(),
        other => match prop(other, "parts").and_then(Value::as_array) {
            Some(parts) => parts.iter().collect(),
            None => vec![other],
        },
    };
    let joined = parts
        .into_iter()
        .filter_map(|p| match p {
            Value::String(s) => Some(s.clone()),
            p => prop(p, "text")
                .filter(|t| truthy(Some(t)))
                .map(|t| to_text(Some(t))),
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    (!joined.is_empty()).then_some(joined)
}

/// A Gemini response schema (or plain JSON Schema) to the JSON Schema Claude's structured outputs accept.
#[must_use]
pub fn to_json_schema(s: &Value) -> Value {
    js_json::as_javascript(Value::Object(schema_object(s)))
}

fn schema_object(s: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(src) = s.as_object() else {
        return out;
    };
    let is_object = |out: &Map<String, Value>| out.get("type") == Some(&Value::from("object"));
    match src.get("type") {
        Some(Value::String(t)) => {
            let t = text::to_lower_case(t);
            if !t.is_empty() && t != "type_unspecified" {
                out.insert("type".into(), t.into());
            }
        }
        Some(Value::Array(types)) => {
            let types: Vec<Value> = types
                .iter()
                .map(|x| text::to_lower_case(&to_text(Some(x))).into())
                .collect();
            out.insert("type".into(), types.into());
        }
        _ => {}
    }
    if let Some(d @ Value::String(_)) = src.get("description") {
        out.insert("description".into(), d.clone());
    }
    if let Some(e @ Value::Array(_)) = src.get("enum") {
        out.insert("enum".into(), e.clone());
    }
    if let Some(f) = src.get("format").and_then(Value::as_str)
        && FORMATS.contains(&f)
    {
        out.insert("format".into(), f.into());
    }
    // `Object.entries`: integer keys first, and an array lists its indexes.
    let entries: Option<Vec<(String, &Value)>> = match src.get("properties") {
        Some(Value::Object(map)) => Some(map.iter().map(|(k, v)| (k.clone(), v)).collect()),
        Some(Value::Array(items)) => Some(
            items
                .iter()
                .enumerate()
                .map(|(i, v)| (i.to_string(), v))
                .collect(),
        ),
        _ => None,
    };
    if let Some(entries) = entries {
        let props: Map<String, Value> = entries
            .into_iter()
            .map(|(k, v)| (k, to_json_schema(v)))
            .collect();
        out.insert("properties".into(), props.into());
        if !truthy(out.get("type")) {
            out.insert("type".into(), "object".into());
        }
    }
    if is_object(&out) || out.contains_key("properties") {
        out.insert("additionalProperties".into(), false.into());
        let props = out
            .entry("properties")
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object()
            .cloned()
            .unwrap_or_default();
        if let Some(Value::Array(required)) = src.get("required") {
            let kept: Vec<Value> = required
                .iter()
                .filter(|k| props.contains_key(&to_text(Some(k))))
                .cloned()
                .collect();
            out.insert("required".into(), kept.into());
        }
    }
    if let Some(items) = src.get("items").filter(|v| truthy(Some(v))) {
        out.insert("items".into(), to_json_schema(items));
    }
    for key in ["anyOf", "oneOf", "allOf"] {
        if let Some(Value::Array(list)) = src.get(key) {
            let name = if key == "oneOf" { "anyOf" } else { key };
            let list: Vec<Value> = list.iter().map(to_json_schema).collect();
            out.insert(name.into(), list.into());
        }
    }
    if src.get("nullable") == Some(&Value::Bool(true))
        && truthy(out.get("type"))
        && !matches!(out.get("type"), Some(Value::Array(_)))
    {
        let mut wrapped = Map::new();
        wrapped.insert("anyOf".into(), json!([out, { "type": "null" }]));
        return wrapped;
    }
    out
}

/// The Claude request for a Gemini one.
#[derive(Clone, Debug)]
pub struct Plan {
    pub body: Value,
    /// The error the SDK throws, before it sends anything, for a limit that is not a whole number of milliseconds.
    pub timeout: Result<Duration, &'static str>,
    pub json: JsonMode,
}

fn whole(n: f64) -> Value {
    // Every whole number below 2^53 prints the same from a double.
    js_json::as_javascript(Value::from(n))
        .as_f64()
        .filter(|n| n.fract() == 0.0 && n.abs() < 9e15)
        .and_then(|n| format!("{n:.0}").parse::<i64>().ok())
        .map_or_else(|| Value::from(n), Value::from)
}

/// `config.httpOptions?.timeout ?? 45000`, held to the SDK's check.
fn claude_timeout(config: &Map<String, Value>) -> Result<Duration, &'static str> {
    match config.get("httpOptions").and_then(|h| prop(h, "timeout")) {
        None | Some(Value::Null) => Ok(Duration::from_millis(CLAUDE_DEFAULT_TIMEOUT_MS)),
        Some(Value::Number(n)) => match n.as_f64() {
            Some(ms) if ms.fract() != 0.0 => Err("timeout must be an integer"),
            Some(ms) if ms < 0.0 => Err("timeout must be a positive integer"),
            Some(ms) => {
                Duration::try_from_secs_f64(ms / 1000.0).map_err(|_| "timeout must be an integer")
            }
            None => Err("timeout must be an integer"),
        },
        Some(_) => Err("timeout must be an integer"),
    }
}

/// The Claude request for a Gemini one, or `None` when only Gemini can answer it.
#[must_use]
pub fn plan_for(req: &GenRequest, claude_model: &str, unasked: Effort) -> Option<Plan> {
    let config = &req.config;
    if config
        .get("tools")
        .and_then(Value::as_array)
        .is_some_and(|tools| !tools.is_empty())
    {
        return None;
    }
    let messages = to_claude_messages(&req.contents)?;
    let wants_json = config
        .get("responseMimeType")
        .and_then(Value::as_str)
        .is_some_and(|mime| mime.contains("json"));
    let schema = config
        .get("responseJsonSchema")
        .filter(|s| !s.is_null())
        .or_else(|| config.get("responseSchema").filter(|s| !s.is_null()));
    let json = match (wants_json, truthy(schema)) {
        (false, _) => JsonMode::No,
        (true, true) => JsonMode::Schema,
        (true, false) => JsonMode::Free,
    };
    let mut system = system_text(config.get("systemInstruction"));
    if json == JsonMode::Free {
        system = Some(match system.filter(|s| !s.is_empty()) {
            Some(s) => format!("{s}\n\n{ANSWER_SUFFIX}"),
            None => ANSWER_SUFFIX.to_owned(),
        });
    }
    let quick = config.get("thinkingConfig").is_some_and(|tc| {
        prop(tc, "thinkingBudget").and_then(Value::as_f64) == Some(0.0)
            || prop(tc, "thinkingLevel")
                .and_then(Value::as_str)
                .is_some_and(|level| {
                    level.eq_ignore_ascii_case("low") || level.eq_ignore_ascii_case("minimal")
                })
    });
    let effort = if quick { Effort::Low } else { unasked };
    let answer = config
        .get("maxOutputTokens")
        .and_then(Value::as_f64)
        .filter(|n| *n > 0.0)
        .unwrap_or(8192.0);
    let mut body = Map::new();
    body.insert("model".into(), claude_model.into());
    body.insert("max_tokens".into(), whole((answer + 4096.0).min(64_000.0)));
    body.insert("messages".into(), messages.into());
    if let Some(system) = system.filter(|s| !s.is_empty()) {
        body.insert("system".into(), system.into());
    }
    let mut output = Map::new();
    output.insert("effort".into(), effort.as_str().into());
    if json == JsonMode::Schema
        && let Some(schema) = schema
    {
        output.insert(
            "format".into(),
            json!({ "type": "json_schema", "schema": to_json_schema(schema) }),
        );
    }
    body.insert("output_config".into(), output.into());
    if let Some(stop) = config.get("stopSequences")
        && (stop.as_array().is_some_and(|a| !a.is_empty())
            || stop.as_str().is_some_and(|s| !s.is_empty()))
    {
        body.insert("stop_sequences".into(), stop.clone());
    }
    Some(Plan {
        body: Value::Object(body),
        timeout: claude_timeout(config),
        json,
    })
}

fn finish_reason(stop: &str) -> &'static str {
    match stop {
        "end_turn" | "stop_sequence" => "STOP",
        "max_tokens" => "MAX_TOKENS",
        "refusal" => "SAFETY",
        _ => "OTHER",
    }
}

/// Strips a ```` ```json ```` fence a free-JSON answer may still wrap itself in.
fn unfence(t: &str) -> &str {
    let t = match text::trim_start(t).strip_prefix("```") {
        Some(rest) => {
            let rest = match rest.get(..4) {
                Some(word) if word.eq_ignore_ascii_case("json") => &rest[4..],
                _ => rest,
            };
            text::trim_start(rest)
        }
        None => t,
    };
    match text::trim_end(t).strip_suffix("```") {
        Some(rest) => text::trim_end(rest),
        None => t,
    }
}

fn content_of(answer: &str) -> Value {
    json!({ "role": "model", "parts": [{ "text": answer }] })
}

/// A Claude message as the Gemini response shape the call sites read. `Err` where the TypeScript throws a `TypeError`.
fn as_gemini_response(msg: &Value, json: JsonMode) -> Result<GenResponse, AiError> {
    let broken = |what: &str| {
        AiError::Claude(ClaudeError {
            name: "TypeError",
            status: None,
            message: format!("the answer has no {what}"),
        })
    };
    let content = prop(msg, "content")
        .and_then(Value::as_array)
        .ok_or_else(|| broken("content"))?;
    let raw: String = content
        .iter()
        .filter(|b| prop(b, "type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| prop(b, "text").filter(|t| !t.is_null()))
        .map(|t| to_text(Some(t)))
        .collect();
    let answer = if json == JsonMode::Free {
        unfence(&raw)
    } else {
        &raw
    };
    let stop = prop(msg, "stop_reason")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let usage = prop(msg, "usage")
        .filter(|u| u.is_object())
        .ok_or_else(|| broken("usage"))?;
    let count = |name: &str| prop(usage, name).and_then(Value::as_i64);
    let prompt = count("input_tokens")
        .unwrap_or(0)
        .saturating_add(count("cache_read_input_tokens").unwrap_or(0))
        .saturating_add(count("cache_creation_input_tokens").unwrap_or(0));
    let output = count("output_tokens");
    Ok(GenResponse {
        text: answer.to_owned(),
        candidates: vec![Candidate {
            content: Some(content_of(answer)),
            finish_reason: Some(finish_reason(stop).to_owned()),
            index: Some(0),
        }],
        usage_metadata: Some(Usage {
            prompt_token_count: Some(prompt),
            candidates_token_count: output,
            total_token_count: output.map(|o| prompt.saturating_add(o)),
            ..Usage::default()
        }),
        model_version: prop(msg, "model")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

/// The owner's monitoring watches this exact line.
fn note_fallback(model: &str, why: &str) {
    let line = json!({ "model": model, "why": text::utf16_truncate(why, 160) });
    match js_json::stringify(&line) {
        Ok(line) => tracing::warn!("[ai] claude → gemini fallback {line}"),
        Err(_) => tracing::warn!("[ai] claude → gemini fallback"),
    }
}

/// The request with the model the Gemini backup answers with.
fn for_gemini(req: &GenRequest) -> GenRequest {
    let mut next = req.clone();
    if req.model.is_empty() || req.model.starts_with("claude") {
        GEMINI_MODEL.clone_into(&mut next.model);
    }
    next
}

/// The backup of [`Ai::generate_content`] gets what is left of the caller's time limit, never a second full one. ⚠️ As in TypeScript, the
/// backups of a stream and of a token count get the whole limit again.
fn with_time_left(mut req: GenRequest, elapsed: Duration) -> GenRequest {
    let limit = req
        .config
        .get("httpOptions")
        .and_then(|h| prop(h, "timeout"));
    let left = if truthy(limit) {
        let left = to_number(limit) - elapsed.as_millis() as f64;
        if left.is_nan() {
            return req;
        }
        whole(left.max(2000.0))
    } else {
        BACKUP_DEFAULT_TIMEOUT_MS.into()
    };
    let mut options = req
        .config
        .get("httpOptions")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    options.insert("timeout".into(), left);
    req.config.insert("httpOptions".into(), options.into());
    req
}

/// `None` when the caller aborted first.
async fn unless_aborted<T>(
    cancel: Option<&CancellationToken>,
    work: impl Future<Output = T>,
) -> Option<T> {
    match cancel {
        None => Some(work.await),
        Some(cancel) => {
            tokio::select! {
                biased;
                () = cancel.cancelled() => None,
                done = work => Some(done),
            }
        }
    }
}

fn aborted(o: &CallOpts) -> bool {
    o.cancel
        .as_ref()
        .is_some_and(CancellationToken::is_cancelled)
}

/// What the stream of an answer is read with.
struct Streaming {
    events: wire::Events,
    head: Option<String>,
    ended: bool,
    cancel: Option<CancellationToken>,
}

fn chunk(answer: &str, finish: Option<&str>) -> GenResponse {
    GenResponse {
        text: answer.to_owned(),
        candidates: vec![Candidate {
            content: Some(content_of(answer)),
            finish_reason: finish.map(str::to_owned),
            index: Some(0),
        }],
        usage_metadata: None,
        model_version: None,
    }
}

fn text_delta(event: &Value) -> Option<&str> {
    let delta = prop(event, "delta")?;
    if prop(event, "type")?.as_str()? != "content_block_delta"
        || prop(delta, "type")?.as_str()? != "text_delta"
    {
        return None;
    }
    prop(delta, "text")?.as_str()
}

fn stop_of(event: &Value) -> Option<&str> {
    if prop(event, "type")?.as_str()? != "message_delta" {
        return None;
    }
    prop(prop(event, "delta")?, "stop_reason")?
        .as_str()
        .filter(|s| !s.is_empty())
}

async fn next_chunk(mut s: Streaming) -> Option<(Result<GenResponse, AiError>, Option<Streaming>)> {
    if let Some(head) = s.head.take() {
        return Some((Ok(chunk(&head, None)), Some(s)));
    }
    if s.ended {
        return None;
    }
    loop {
        let Some(next) = unless_aborted(s.cancel.as_ref(), s.events.next()).await else {
            s.ended = true;
            return Some((Err(AiError::Aborted), Some(s)));
        };
        match next {
            Ok(None) => return None,
            Err(e) => {
                s.ended = true;
                return Some((Err(AiError::Claude(e)), Some(s)));
            }
            Ok(Some(event)) => {
                if let Some(t) = text_delta(&event) {
                    return Some((Ok(chunk(t, None)), Some(s)));
                }
                if let Some(stop) = stop_of(&event) {
                    return Some((Ok(chunk("", Some(finish_reason(stop)))), Some(s)));
                }
            }
        }
    }
}

/// The app's AI client. Without `claude` it is the Gemini client alone and passes every request through untouched.
#[derive(Clone)]
pub struct Ai {
    pub claude: Option<Arc<ClaudeHttp>>,
    pub gemini: Option<Arc<dyn GeminiApi>>,
    pub model: &'static str,
    pub unasked: Effort,
}

impl std::fmt::Debug for Ai {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ai")
            .field("claude", &self.claude.is_some())
            .field("gemini", &self.gemini.is_some())
            .field("model", &self.model)
            .field("unasked", &self.unasked)
            .finish()
    }
}

impl Ai {
    /// `None` only when there is neither.
    #[must_use]
    pub fn claude_first(
        claude: Option<Arc<ClaudeHttp>>,
        gemini: Option<Arc<dyn GeminiApi>>,
        model: &'static str,
    ) -> Option<Ai> {
        (claude.is_some() || gemini.is_some()).then_some(Ai {
            claude,
            gemini,
            model,
            unasked: Effort::Medium,
        })
    }

    fn reseat(&self, model: &'static str, unasked: Effort) -> Ai {
        let mut next = self.clone();
        if next.claude.is_some() {
            next.model = model;
            next.unasked = unasked;
        }
        next
    }

    /// The same model, thinking at `high` unless the call asks for less.
    #[must_use]
    pub fn as_judge(&self) -> Ai {
        self.reseat(CLAUDE_MODEL, Effort::High)
    }

    /// The second of two reads that must agree: a different model from every other call's.
    #[must_use]
    pub fn as_second_reader(&self) -> Ai {
        self.reseat(CLAUDE_SECOND_READER_MODEL, Effort::High)
    }

    async fn ask_gemini(&self, req: &GenRequest, o: &CallOpts) -> Result<GenResponse, AiError> {
        let gemini = self.gemini.as_ref().ok_or(AiError::NeedsGemini)?;
        match unless_aborted(o.cancel.as_ref(), gemini.generate_content(req, o)).await {
            None => Err(AiError::Aborted),
            Some(answer) => answer.map_err(AiError::Gemini),
        }
    }

    async fn backup(
        &self,
        req: &GenRequest,
        o: &CallOpts,
        why: String,
        started: Instant,
    ) -> Result<GenResponse, AiError> {
        if self.gemini.is_none() {
            return Err(AiError::NoBackup { why });
        }
        note_fallback(self.model, &why);
        let next = with_time_left(for_gemini(req), started.elapsed());
        self.ask_gemini(&next, o).await
    }

    pub async fn generate_content(
        &self,
        req: &GenRequest,
        o: &CallOpts,
    ) -> Result<GenResponse, AiError> {
        let Some(claude) = &self.claude else {
            return self.ask_gemini(req, o).await;
        };
        let Some(plan) = plan_for(req, self.model, self.unasked) else {
            return self.ask_gemini(&for_gemini(req), o).await;
        };
        let started = Instant::now();
        let asked = claude.ask(wire::MESSAGES, &plan.body, plan.timeout);
        let msg = match unless_aborted(o.cancel.as_ref(), asked).await {
            None => return Err(AiError::Aborted),
            Some(Ok(msg)) => msg,
            Some(Err(_)) if aborted(o) => return Err(AiError::Aborted),
            Some(Err(e)) => {
                let why = format!("{}: {}", e.name, e.message);
                return self.backup(req, o, why, started).await;
            }
        };
        let stop = prop(&msg, "stop_reason").and_then(Value::as_str);
        if let Some(why @ ("refusal" | "schema_enforcement_failed")) = stop {
            return self.backup(req, o, why.to_owned(), started).await;
        }
        let out = as_gemini_response(&msg, plan.json)?;
        if plan.json != JsonMode::No
            && stop != Some("max_tokens")
            && js_json::parse(&out.text).is_err()
        {
            return self.backup(req, o, "not JSON".to_owned(), started).await;
        }
        Ok(out)
    }

    async fn stream_gemini(
        &self,
        req: &GenRequest,
        o: &CallOpts,
    ) -> Result<BoxStream<'static, Result<GenResponse, AiError>>, AiError> {
        let gemini = self.gemini.as_ref().ok_or(AiError::NeedsGeminiStream)?;
        match unless_aborted(o.cancel.as_ref(), gemini.generate_content_stream(req, o)).await {
            None => Err(AiError::Aborted),
            Some(Err(e)) => Err(AiError::Gemini(e)),
            Some(Ok(chunks)) => Ok(Box::pin(chunks.map(|c| c.map_err(AiError::Gemini)))),
        }
    }

    pub async fn generate_content_stream(
        &self,
        req: &GenRequest,
        o: &CallOpts,
    ) -> Result<BoxStream<'static, Result<GenResponse, AiError>>, AiError> {
        let Some(claude) = &self.claude else {
            return self.stream_gemini(req, o).await;
        };
        let Some(plan) = plan_for(req, self.model, self.unasked) else {
            return self.stream_gemini(&for_gemini(req), o).await;
        };
        // Read up to the first word before answering: a Claude failure that early still falls back.
        let head = async {
            let mut events = claude.stream(&plan.body, plan.timeout).await?;
            let (mut head, mut ended) = (None, false);
            loop {
                let Some(event) = events.next().await? else {
                    ended = true;
                    break;
                };
                if let Some(t) = text_delta(&event) {
                    head = Some(t.to_owned());
                    break;
                }
                if stop_of(&event) == Some("refusal") {
                    return Err(ClaudeError {
                        name: "Error",
                        status: None,
                        message: "refusal".to_owned(),
                    });
                }
            }
            Ok((events, head, ended))
        };
        let e = match unless_aborted(o.cancel.as_ref(), head).await {
            None => return Err(AiError::Aborted),
            Some(Ok((events, head, ended))) => {
                let state = Streaming {
                    events,
                    head,
                    ended,
                    cancel: o.cancel.clone(),
                };
                let chunks =
                    stream::unfold(Some(state), |state| async move { next_chunk(state?).await });
                return Ok(Box::pin(chunks));
            }
            Some(Err(e)) => e,
        };
        if aborted(o) {
            return Err(AiError::Aborted);
        }
        if self.gemini.is_none() {
            return Err(AiError::Claude(e));
        }
        note_fallback(self.model, &e.message);
        self.stream_gemini(&for_gemini(req), o).await
    }

    /// `totalTokens`, `None` where the answer has none.
    pub async fn count_tokens(
        &self,
        req: &GenRequest,
        o: &CallOpts,
    ) -> Result<Option<i64>, AiError> {
        let mut next = None;
        if let Some(claude) = &self.claude {
            if let Some(messages) = to_claude_messages(&req.contents) {
                let mut body = Map::new();
                body.insert("model".into(), self.model.into());
                body.insert("messages".into(), messages.into());
                if let Some(system) =
                    system_text(req.config.get("systemInstruction")).filter(|s| !s.is_empty())
                {
                    body.insert("system".into(), system.into());
                }
                let body = Value::Object(body);
                let asked = claude.ask(wire::COUNT_TOKENS, &body, claude_timeout(&req.config));
                match unless_aborted(o.cancel.as_ref(), asked).await {
                    None => return Err(AiError::Aborted),
                    Some(Ok(answer)) if !answer.is_null() => {
                        return Ok(prop(&answer, "input_tokens").and_then(Value::as_i64));
                    }
                    Some(answer) => {
                        if aborted(o) {
                            return Err(AiError::Aborted);
                        }
                        // An empty answer is a `TypeError` inside the `try`.
                        if self.gemini.is_none() {
                            return Err(AiError::Claude(answer.err().unwrap_or(ClaudeError {
                                name: "TypeError",
                                status: None,
                                message: "the answer has no input_tokens".to_owned(),
                            })));
                        }
                    }
                }
            }
            next = Some(for_gemini(req));
        }
        let gemini = self.gemini.as_ref().ok_or(AiError::NotConfigured)?;
        let req = next.as_ref().unwrap_or(req);
        match unless_aborted(o.cancel.as_ref(), gemini.count_tokens(req, o)).await {
            None => Err(AiError::Aborted),
            Some(total) => total.map_err(AiError::Gemini),
        }
    }
}

/// Whether Claude answers first (the Anthropic key is set).
#[must_use]
pub fn claude_configured(k: &AiEnv) -> bool {
    k.get("ANTHROPIC_API_KEY")
        .is_some_and(|key| !text::trim(key).is_empty())
}

#[must_use]
pub fn ai_recipient(k: &AiEnv) -> AiRecipient {
    let google = k.get("GEMINI_LOCATION").unwrap_or("global");
    if claude_configured(k) {
        AiRecipient {
            recipient: "Anthropic (Claude); Google Cloud (Vertex AI, Gemini) as backup".to_owned(),
            location: format!("United States (Anthropic); Google {google} (backup)"),
        }
    } else {
        AiRecipient {
            recipient: "Google Cloud (Vertex AI, Gemini)".to_owned(),
            location: google.to_owned(),
        }
    }
}

/// Claude first (`model`), the given Gemini client as backup, or that Gemini client alone without a key. The caller keeps the result
/// for the life of the process, as the TypeScript keeps its Anthropic client.
#[must_use]
pub fn claude_first(
    env: &AiEnv,
    gemini: Option<Arc<dyn GeminiApi>>,
    model: &'static str,
) -> Option<GoogleGenAI> {
    Ai::claude_first(ClaudeHttp::from_env(env).map(Arc::new), gemini, model)
}
