//! `src/app/api/admin/brands/ai/route.ts`; unit `area:admin-brands#1`, note `area-admin-brands-1.md`.
//!
//! The model proposes a brand's canonical name and a simple-icons slug; only a slug that has a drawing is answered. No database. The
//! Gemini backup has the 45 s that the Gemini client gives every call without a limit of its own (decision 50; TypeScript: none).
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_ai::{
    claude_first::{Ai, AiEnv, CallOpts, GenRequest},
    gemini::GeminiClients,
};
use eno_base::{
    brand_icons::{icon_for_brand, icon_path_for_slug},
    brand_normalize::normalize_brand,
    gemini_model::{BACKGROUND_MODEL, quick_thinking},
};
use eno_core::cx::Cx;
use eno_guard::{ApiError, Json, code, exports};
use js_compat::{
    text::{to_lower_case, trim, utf16_truncate},
    value::truthy,
};
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::brands::{Auth, admins_only, body_of, property, text_of};

/// The client is made at the first request of an admin and kept for the life of the router.
pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let kept: Arc<OnceLock<GeminiClients>> = Arc::default();
    let post = async move |State(cx): State<Cx>, request: Request| {
        admins_only(&cx, &auth, request, async |request| {
            let clients = kept.get_or_init(|| GeminiClients::new(AiEnv::new(cx.config.clone())));
            suggest(clients.get_gemini(), request).await
        })
        .await
    };
    Router::new().route("/api/admin/brands/ai", exports().post(post).done())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Suggestion {
    name: String,
    icon_slug: Option<String>,
    icon_path: Option<&'static str>,
    note: Option<String>,
}

fn request_for(input: &str) -> GenRequest {
    let prompt = format!(
        r#"You help curate a brand catalogue. For the brand name "{input}", return:
- "canonical": the brand's correct, canonical English display name (fix casing/typos, drop product/model words). E.g. "appl iphone" → "Apple", "huawi" → "Huawei", "bugaboo strollers" → "Bugaboo".
- "slug": IF this is a well-known brand likely present in the simple-icons icon set, its simple-icons slug (lowercase, letters/digits only, e.g. "apple", "samsung", "nike", "ikea", "mercedes"); otherwise "". Do not guess for obscure/local brands.
- "note": a short (≤12 word) description of what the brand makes.
Return ONLY JSON."#
    );
    let (thinking, most) = quick_thinking(BACKGROUND_MODEL, 256);
    let text = json!({ "type": "STRING" });
    let mut config = Map::new();
    config.insert("temperature".into(), json!(0.1));
    config.insert("thinkingConfig".into(), json!(thinking));
    config.insert("maxOutputTokens".into(), json!(most));
    config.insert("responseMimeType".into(), json!("application/json"));
    config.insert(
        "responseSchema".into(),
        json!({
            "type": "OBJECT",
            "properties": { "canonical": text, "slug": text, "note": text },
            "required": ["canonical", "slug"],
        }),
    );
    GenRequest {
        model: BACKGROUND_MODEL.to_owned(),
        contents: Value::String(prompt),
        config,
    }
}

fn ai_failed(error: impl std::fmt::Display) -> ApiError {
    tracing::error!(%error, "[admin/brands/ai]");
    ApiError::new(code!("ai_failed"), StatusCode::BAD_GATEWAY)
}

/// The model's text without its code fence, parsed: what the `try` of the route covers beside the call.
fn parsed_of(text: &str) -> Result<Value, ApiError> {
    let mut text = trim(text);
    if let Some(rest) = text.strip_prefix("```") {
        let tagged = rest
            .get(..4)
            .is_some_and(|tag| tag.eq_ignore_ascii_case("json"));
        let rest = if tagged { &rest[4..] } else { rest };
        text = trim(rest.strip_suffix("```").unwrap_or(rest));
    }
    let text = if text.is_empty() { "{}" } else { text };
    js_compat::json::parse(text).map_err(ai_failed)
}

/// `(parsed.key || '').trim()`: a truthy value that is no text has no `trim`, and `null` has no properties.
fn field<'a>(parsed: &'a Value, key: &str) -> Result<&'a str, ApiError> {
    let value = property(parsed, key)?;
    match value {
        Some(Value::String(text)) => Ok(trim(text)),
        value if !truthy(value) => Ok(""),
        _ => {
            tracing::error!(key, "[admin/brands/ai] the answer has no text there");
            Err(ApiError::internal())
        }
    }
}

fn suggestion_from(input: &str, parsed: &Value) -> Result<Suggestion, ApiError> {
    let name = utf16_truncate(field(parsed, "canonical")?, 60);
    let name = if name.is_empty() {
        input.to_owned()
    } else {
        name
    };
    let slug = field(parsed, "slug")?;
    // Asked here, so that an answer that is refused needs no logo.
    let note = utf16_truncate(field(parsed, "note")?, 120);
    let guess: String = to_lower_case(slug)
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect();
    let guessed =
        Some(guess).filter(|guess| !guess.is_empty() && icon_path_for_slug(Some(guess)).is_some());
    let icon_slug = guessed
        .or_else(|| icon_for_brand(&normalize_brand(&name)).map(|icon| icon.slug.to_owned()));
    let icon_path = icon_path_for_slug(icon_slug.as_deref());
    Ok(Suggestion {
        name,
        icon_slug,
        icon_path,
        note: Some(note).filter(|note| !note.is_empty()),
    })
}

/// The order of TypeScript: no AI answers 503 before the body is read.
async fn suggest(ai: Option<&Ai>, request: Request) -> Result<Response, ApiError> {
    let Some(ai) = ai else {
        return Err(ApiError::new(
            code!("ai_unavailable"),
            StatusCode::SERVICE_UNAVAILABLE,
        ));
    };
    let body = body_of(request).await?;
    let name = property(&body, "name")?;
    let input = match name {
        Some(name) if truthy(Some(name)) => text_of(name)?,
        _ => String::new(),
    };
    let input = utf16_truncate(trim(&input), 80);
    if input.is_empty() {
        return Err(ApiError::new(
            code!("missing_name"),
            StatusCode::BAD_REQUEST,
        ));
    }
    let answer = ai
        .generate_content(&request_for(&input), &CallOpts::default())
        .await
        .map_err(ai_failed)?;
    let parsed = parsed_of(&answer.text)?;
    Ok(Json(suggestion_from(&input, &parsed)?).into_response())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "brands_ai_tests.rs"]
mod tests;
