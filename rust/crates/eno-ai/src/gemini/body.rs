//! What `@google/genai` 3.12.0 makes of a request: the path of the model and the JSON body.

use crate::claude_first::{GeminiError, GenRequest};
use js_compat::value::truthy;
use serde_json::{Map, Value, json};

/// The keys of `config` that go into `generationConfig` as they are.
const GENERATION: [&str; 18] = [
    "temperature",
    "topP",
    "topK",
    "candidateCount",
    "maxOutputTokens",
    "stopSequences",
    "responseLogprobs",
    "logprobs",
    "presencePenalty",
    "frequencyPenalty",
    "seed",
    "responseMimeType",
    "responseJsonSchema",
    "responseModalities",
    "mediaResolution",
    "thinkingConfig",
    "imageConfig",
    "speechConfig",
];
/// The keys of `config` that go beside `contents`.
const TOP: [&str; 6] = [
    "safetySettings",
    "tools",
    "toolConfig",
    "labels",
    "serviceTier",
    "cachedContent",
];
const TYPES: [&str; 8] = [
    "TYPE_UNSPECIFIED",
    "STRING",
    "NUMBER",
    "INTEGER",
    "BOOLEAN",
    "ARRAY",
    "OBJECT",
    "NULL",
];

pub(super) fn error(message: impl Into<String>) -> GeminiError {
    GeminiError {
        name: "Error".to_owned(),
        status: None,
        message: message.into(),
    }
}

/// `tModel`.
pub(super) fn model_path(vertex: bool, model: &str) -> Result<String, GeminiError> {
    if model.is_empty() {
        return Err(error("model is required and must be a string"));
    }
    if model.contains("..") || model.contains('?') || model.contains('&') {
        return Err(error("invalid model parameter"));
    }
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| model.starts_with(p));
    Ok(if !vertex {
        if starts(&["models/", "tunedModels/"]) {
            model.to_owned()
        } else {
            format!("models/{model}")
        }
    } else if starts(&["publishers/", "projects/", "models/"]) {
        model.to_owned()
    } else if let Some((publisher, rest)) = model.split_once('/') {
        // `split('/', 2)` drops what follows a second slash.
        let name = rest.split('/').next().unwrap_or_default();
        format!("publishers/{publisher}/models/{name}")
    } else {
        format!("publishers/google/models/{model}")
    })
}

fn is_content(v: &Value) -> bool {
    v.get("parts").is_some_and(Value::is_array)
}

fn is_function_part(v: &Value) -> bool {
    v.get("functionCall").is_some() || v.get("functionResponse").is_some()
}

fn part(v: &Value) -> Result<Value, GeminiError> {
    match v {
        Value::Null => Err(error("PartUnion is required")),
        Value::Object(_) | Value::Array(_) => Ok(v.clone()),
        Value::String(text) => Ok(json!({ "text": text })),
        Value::Number(_) => Err(error("Unsupported part type: number")),
        Value::Bool(_) => Err(error("Unsupported part type: boolean")),
    }
}

fn parts(v: &Value) -> Result<Vec<Value>, GeminiError> {
    match v {
        Value::Null => Err(error("PartListUnion is required")),
        Value::Array(items) if items.is_empty() => Err(error("PartListUnion is required")),
        Value::Array(items) => items.iter().map(part).collect(),
        one => Ok(vec![part(one)?]),
    }
}

fn content(v: &Value) -> Result<Value, GeminiError> {
    if v.is_null() {
        return Err(error("ContentUnion is required"));
    }
    if is_content(v) {
        return Ok(v.clone());
    }
    Ok(json!({ "role": "user", "parts": parts(v)? }))
}

/// `tContents`.
fn contents(v: &Value) -> Result<Vec<Value>, GeminiError> {
    const WRAP: &str = "To specify functionCall or functionResponse parts, please wrap them";
    let items = match v {
        Value::Null => return Err(error("contents are required")),
        Value::Array(items) if items.is_empty() => return Err(error("contents are required")),
        Value::Array(items) => items,
        one if is_function_part(one) => {
            return Err(error(format!(
                "{WRAP} in a Content object, specifying the role for them"
            )));
        }
        one => return Ok(vec![content(one)?]),
    };
    let all_content = items.first().is_some_and(is_content);
    for item in items {
        if is_content(item) != all_content {
            return Err(error(
                "Mixing Content and Parts is not supported, please group the parts into a the appropriate Content objects and specify the roles for them",
            ));
        }
        if !all_content && is_function_part(item) {
            return Err(error(format!(
                "{WRAP}, and any other parts, in Content objects as appropriate, specifying the role for them"
            )));
        }
    }
    if all_content {
        Ok(items.clone())
    } else {
        Ok(vec![json!({ "role": "user", "parts": parts(v)? })])
    }
}

fn type_name(v: &str) -> &'static str {
    let upper = v.to_uppercase();
    TYPES
        .iter()
        .find(|t| **t == upper)
        .copied()
        .unwrap_or("TYPE_UNSPECIFIED")
}

fn is_null_type(v: &Value) -> bool {
    v.get("type").and_then(Value::as_str) == Some("null")
}

/// `processJsonSchema`: what `responseSchema` is sent as.
fn schema(input: &Value) -> Result<Value, GeminiError> {
    let Some(mut map) = input.as_object() else {
        return Ok(json!({}));
    };
    if truthy(map.get("type")) && truthy(map.get("anyOf")) {
        return Err(error("type and anyOf cannot be both populated."));
    }
    let mut out = Map::new();
    if let Some([a, b]) = map
        .get("anyOf")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
    {
        let other = if is_null_type(a) {
            Some(b)
        } else if is_null_type(b) {
            Some(a)
        } else {
            None
        };
        if let Some(other) = other {
            out.insert("nullable".into(), true.into());
            if let Some(other) = other.as_object() {
                map = other;
            }
        }
    }
    if let Some(list) = map.get("type").and_then(Value::as_array) {
        let names: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
        if names.contains(&"null") {
            out.insert("nullable".into(), true.into());
        }
        let others: Vec<&str> = names.into_iter().filter(|n| *n != "null").collect();
        if let [one] = others.as_slice() {
            out.insert("type".into(), type_name(one).into());
        } else {
            let any: Vec<Value> = others
                .iter()
                .map(|n| json!({ "type": type_name(n) }))
                .collect();
            out.insert("anyOf".into(), any.into());
        }
    }
    for (name, value) in map {
        if value.is_null() || name == "additionalProperties" {
            continue;
        }
        let value = match name.as_str() {
            "type" => match value {
                Value::Array(_) => continue,
                Value::String(t) if t == "null" => {
                    return Err(error(
                        "type: null can not be the only possible type for the field.",
                    ));
                }
                Value::String(t) => type_name(t).into(),
                _ => return Err(error("fieldValue.toUpperCase is not a function")),
            },
            "items" => schema(value)?,
            "anyOf" => {
                let mut list = Vec::new();
                for item in value.as_array().into_iter().flatten() {
                    if is_null_type(item) {
                        out.insert("nullable".into(), true.into());
                    } else {
                        list.push(schema(item)?);
                    }
                }
                list.into()
            }
            "properties" => {
                let mut each = Map::new();
                for (key, one) in value.as_object().into_iter().flatten() {
                    each.insert(key.clone(), schema(one)?);
                }
                Value::Object(each)
            }
            _ => value.clone(),
        };
        out.insert(name.clone(), value);
    }
    Ok(Value::Object(out))
}

fn given<'a>(config: &'a Map<String, Value>, name: &str) -> Option<&'a Value> {
    config.get(name).filter(|v| !v.is_null())
}

fn contents_of(req: &GenRequest) -> Result<Map<String, Value>, GeminiError> {
    let mut body = Map::new();
    if !req.contents.is_null() {
        body.insert("contents".into(), contents(&req.contents)?.into());
    }
    Ok(body)
}

/// The body of `generateContent` and `streamGenerateContent`.
pub(super) fn generate(req: &GenRequest) -> Result<Value, GeminiError> {
    let mut body = contents_of(req)?;
    let config = &req.config;
    if config.is_empty() {
        return Ok(Value::Object(body));
    }
    let mut generation = Map::new();
    if let Some(system) = given(config, "systemInstruction") {
        body.insert("systemInstruction".into(), content(system)?);
    }
    for name in TOP {
        if let Some(value) = given(config, name) {
            body.insert(name.into(), value.clone());
        }
    }
    for name in GENERATION {
        if let Some(value) = given(config, name) {
            generation.insert(name.into(), value.clone());
        }
    }
    if let Some(wanted) = given(config, "responseSchema") {
        // A real JSON Schema is sent as one, untouched.
        if wanted.get("$schema").is_some() && !truthy(config.get("responseJsonSchema")) {
            generation.insert("responseJsonSchema".into(), wanted.clone());
        } else {
            generation.insert("responseSchema".into(), schema(wanted)?);
        }
    }
    body.insert("generationConfig".into(), Value::Object(generation));
    Ok(Value::Object(body))
}

/// The body of `countTokens`.
pub(super) fn count(vertex: bool, req: &GenRequest) -> Result<Value, GeminiError> {
    let mut body = contents_of(req)?;
    let config = &req.config;
    for name in ["systemInstruction", "tools", "generationConfig"] {
        if !vertex && config.contains_key(name) {
            return Err(error(format!(
                "{name} parameter is only supported in Gemini Enterprise Agent Platform mode, not in Gemini Developer API mode."
            )));
        }
        let Some(value) = given(config, name) else {
            continue;
        };
        let value = if name == "systemInstruction" {
            content(value)?
        } else {
            value.clone()
        };
        body.insert(name.into(), value);
    }
    Ok(Value::Object(body))
}
