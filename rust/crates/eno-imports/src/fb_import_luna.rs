//! `src/lib/fb-import/luna.ts`; unit `shared:lib/fb-import#1`, note `shared-lib_fb-import-1.md`.
//!
//! Luna does the import's AI work, Gemini is its fallback (`fb_import_sort`). An error carries its status, never the
//! listing's words.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

#[cfg(test)]
mod tests;

use std::time::Duration;

use eno_classroom::llm_openai::OpenAiConfig;
use eno_fetch::{Bounds, Call, Failure};
use js_compat::{json, value};
use serde_json::{Map, Value};

pub const FB_IMPORT_MODEL: &str = "gpt-6-luna";
/// The whole call, body included. The byte limit is new: an answer has at most 4096 tokens.
const LUNA: Bounds = Bounds::new(Duration::from_secs(30), 8 << 20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LunaError {
    Off,
    Status(u16),
    NoAnswer,
    Call(Failure),
}

impl std::fmt::Display for LunaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Off => f.write_str("luna_off"),
            Self::Status(status) => write!(f, "luna_{status}"),
            Self::NoAnswer => f.write_str("luna_no_answer"),
            Self::Call(failure) => failure.fmt(f),
        }
    }
}

impl std::error::Error for LunaError {}

impl From<Failure> for LunaError {
    fn from(failure: Failure) -> Self {
        Self::Call(failure)
    }
}

/// Vertex's schema in the form OpenAI's strict mode takes: lower-case types, every field required, nothing extra.
#[must_use]
pub fn strict_schema(schema: &Value) -> Value {
    let mut out = Map::new();
    let kind = js_compat::text::to_lower_case(&value::to_text(schema.get("type")));
    let kind = if value::truthy(schema.get("nullable")) {
        Value::from(vec![kind, "null".to_owned()])
    } else {
        Value::from(kind)
    };
    out.insert("type".to_owned(), kind);
    if let Some(values) = schema.get("enum").filter(|v| value::truthy(Some(v))) {
        out.insert("enum".to_owned(), values.clone());
    }
    if let Some(items) = schema.get("items").filter(|v| value::truthy(Some(v))) {
        out.insert("items".to_owned(), strict_schema(items));
    }
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        let strict: Map<String, Value> = properties
            .iter()
            .map(|(k, v)| (k.clone(), strict_schema(v)))
            .collect();
        out.insert("properties".to_owned(), Value::Object(strict));
        let required: Vec<&String> = properties.keys().collect();
        out.insert("required".to_owned(), serde_json::json!(required));
        out.insert("additionalProperties".to_owned(), Value::Bool(false));
    }
    Value::Object(out)
}

/// The model's text out of a Responses API answer, or `None` if it refused or ran out of room.
#[must_use]
pub fn output_text(answer: &Value) -> Option<&str> {
    if answer.get("status")?.as_str()? != "completed" {
        return None;
    }
    let is = |v: &Value, kind: &str| v.get("type").and_then(Value::as_str) == Some(kind);
    answer
        .get("output")?
        .as_array()?
        .iter()
        .filter(|item| is(item, "message"))
        .filter_map(|item| item.get("content")?.as_array())
        .flatten()
        .filter(|part| is(part, "output_text"))
        .find_map(|part| part.get("text")?.as_str().filter(|t| !t.is_empty()))
}

/// The body, in the order TypeScript writes it.
fn body(system: &str, schema: &Value, listing: &str, photo: Option<&str>) -> Value {
    let mut content = Vec::new();
    if let Some(photo) = photo.filter(|p| !p.is_empty()) {
        content.push(serde_json::json!({ "type": "input_image", "image_url": format!("data:image/jpeg;base64,{photo}") }));
    }
    content.push(serde_json::json!({ "type": "input_text", "text": listing }));
    serde_json::json!({
        "model": FB_IMPORT_MODEL,
        "instructions": system,
        "input": [{ "role": "user", "content": content }],
        "reasoning": { "effort": "low" },
        "text": { "format": { "type": "json_schema", "name": "answer", "strict": true, "schema": strict_schema(schema) } },
        "max_output_tokens": 4096,
        "store": false,
    })
}

/// `askLuna`. `config` is `open_ai_config`'s answer; `None` asks nothing.
pub async fn ask_luna(
    config: Option<&OpenAiConfig>,
    system: &str,
    schema: &Value,
    listing: &str,
    photo: Option<&str>,
) -> Result<String, LunaError> {
    let config = config.ok_or(LunaError::Off)?;
    let call = Call::post(format!("{}/v1/responses", config.url))
        .bearer(&config.key)
        .json(&body(system, schema, listing, photo));
    let reply = config.fetch.send(call, LUNA).await?;
    if !reply.ok() {
        return Err(LunaError::Status(reply.status()));
    }
    let bytes = reply.bytes().await?;
    let answer = json::parse_bytes(&bytes).map_err(|_| Failure::NotJson)?;
    output_text(&answer)
        .map(str::to_owned)
        .ok_or(LunaError::NoAnswer)
}
