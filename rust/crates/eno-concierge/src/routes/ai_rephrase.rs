//! `src/app/api/ai/rephrase/route.ts`; unit `area:ai#1`, note `area-ai-1.md`.
//!
//! AI "Polish": the seller's rough description as clean listing copy, without new facts, in the language of the app. What the three
//! routes of this unit share (who asks, the model client, how JavaScript reads a field) stands here too.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_ai::{
    claude_first::{Ai, CallOpts, GenRequest},
    gemini::GeminiClients,
};
use eno_base::{
    gemini_model::{BACKGROUND_MODEL, quick_thinking},
    phone::contains_phone_number,
    strip_md::strip_markdown,
};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_guard::{ClientIp, Json, bare_500, error_text, exports, read_bytes};
use eno_session::admin::{Caller, put_set_cookies};
use eno_trust::ai_guard::ai_guard;
use js_compat::{
    text::{trim, utf16_len, utf16_truncate},
    value::{to_text, truthy},
};
use serde_json::{Map, Value, json};

const PATH: &str = "/api/ai/rephrase";
/// In UTF-16 units, as `slice` counts.
const MAX_IN: usize = 5000;
/// Next's proxy keeps no more of a body than this. A longer one is answered as one that cannot be read.
pub(super) const MAX_BODY: usize = 10 * 1024 * 1024;

/// What a route keeps for the life of the process.
pub(super) struct Door {
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
    clients: Arc<GeminiClients>,
}

impl Door {
    pub(super) fn new(clients: Arc<GeminiClients>) -> Self {
        Self {
            auth: OnceLock::new(),
            clients,
        }
    }

    /// `getGemini()`
    pub(super) fn ai(&self) -> Option<&Ai> {
        self.clients.get_gemini()
    }

    /// `None` without a sign-in service: then nobody is signed in.
    pub(super) fn caller(&self, cx: &Cx, request: &Request) -> Option<Caller> {
        let Ok(Some(http)) = self.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
            tracing::error!("[ai] no sign-in with these settings");
            return None;
        };
        let visitor = request.extensions().get::<ClientIp>();
        let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        Some(Caller::new(cx, http, request.headers(), visitor))
    }
}

/// `getCurrentProfileId()`
pub(super) async fn profile_id(caller: Option<&Caller>) -> Option<String> {
    caller?.profile_id().await.map(str::to_owned)
}

/// A refreshed session reaches the browser with every answer.
pub(super) fn finished(caller: Option<&Caller>, mut response: Response) -> Response {
    if let Some(caller) = caller {
        put_set_cookies(caller, response.headers_mut());
    }
    response
}

/// `String(value || '')`. `None` where JavaScript throws: an object, or an array with one, that has its own `toString`.
pub(super) fn string_or_empty(value: Option<&Value>) -> Option<String> {
    fn throws(value: &Value) -> bool {
        match value {
            Value::Object(fields) => fields.contains_key("toString"),
            Value::Array(items) => items.iter().any(throws),
            _ => false,
        }
    }
    match value {
        Some(value) if truthy(Some(value)) => (!throws(value)).then(|| to_text(Some(value))),
        _ => Some(String::new()),
    }
}

/// `await req.json()`; `Err` is what the route answers for a body it cannot read.
pub(super) async fn json_body(request: Request) -> Result<Value, Box<Response>> {
    let bad = || Box::new(error_text(StatusCode::BAD_REQUEST, "bad_request"));
    let bytes = read_bytes(request, MAX_BODY).await.map_err(|_| bad())?;
    js_compat::json::parse_bytes(&bytes).map_err(|_| bad())
}

/// `clients` are the process's; [`Cx`] has no place for them.
pub fn routes(clients: Arc<GeminiClients>) -> Router<Cx> {
    let door = Arc::new(Door::new(clients));
    let post = async move |State(cx): State<Cx>, request: Request| {
        let Some(ai) = door.ai() else {
            return unavailable();
        };
        let caller = door.caller(&cx, &request);
        let gate = async {
            let me = profile_id(caller.as_ref()).await;
            ai_guard(&cx.db, me.as_deref(), "rephrase", 60, false).await
        };
        let response = answer(ai, gate, request).await;
        finished(caller.as_ref(), response)
    };
    Router::new().route(PATH, exports().post(post).done())
}

/// Said before anybody is asked who they are.
pub(super) fn unavailable() -> Response {
    error_text(StatusCode::SERVICE_UNAVAILABLE, "ai_unavailable")
}

async fn answer(
    ai: &Ai,
    gate: impl Future<Output = Result<(), Box<Response>>>,
    request: Request,
) -> Response {
    if let Err(refused) = gate.await {
        return *refused;
    }
    let body = match json_body(request).await {
        Ok(body) => body,
        Err(refused) => return *refused,
    };
    // Reading a property of `null` throws.
    if body.is_null() {
        return bare_500();
    }
    let Some(text) = string_or_empty(body.get("text")) else {
        return bare_500();
    };
    let text = utf16_truncate(trim(&text), MAX_IN);
    if utf16_len(&text) < 3 {
        return error_text(StatusCode::BAD_REQUEST, "too_short");
    }
    let vietnamese = body.get("lang").and_then(Value::as_str) == Some("vi");
    let language = if vietnamese { "Vietnamese" } else { "English" };
    let failed = || error_text(StatusCode::BAD_GATEWAY, "ai_failed");
    let out = match ai
        .generate_content(&request_of(&text, language), &CallOpts::default())
        .await
    {
        Ok(out) => out.text,
        Err(error) => {
            tracing::error!(?error, "[ai/rephrase]");
            return failed();
        }
    };
    let out = trim(&out);
    if out.is_empty() {
        return failed();
    }
    // A phone number that the model slipped in: the seller keeps their own words.
    if contains_phone_number(out) {
        return Json(json!({ "text": text })).into_response();
    }
    let clean = utf16_truncate(&strip_markdown(out), MAX_IN);
    Json(json!({ "text": clean })).into_response()
}

fn request_of(text: &str, language: &str) -> GenRequest {
    let (thinking, most) = quick_thinking(BACKGROUND_MODEL, 1200);
    let mut config = Map::new();
    config.insert("temperature".into(), json!(0.4));
    config.insert("thinkingConfig".into(), json!(thinking));
    config.insert("maxOutputTokens".into(), json!(most));
    GenRequest {
        model: BACKGROUND_MODEL.to_owned(),
        contents: Value::String(prompt(text, language)),
        config,
    }
}

/// Byte for byte the template of the route.
fn prompt(text: &str, language: &str) -> String {
    format!(
        r#"You are writing a professional product listing description for eno.vn, a marketplace for expats in Vietnam.
Rewrite the seller's text below into clear, persuasive, easy-to-skim copy — WITHOUT inventing or changing any facts. Never add specs, prices, model numbers, brands, or claims that are not in the original; if a detail isn't given, leave it out.

Structure the result like this:
1. Open with a short benefit-led hook (1–2 sentences): what makes the item worth buying and who it suits — lead with benefits, not just features.
2. Then a few scannable bullet points (each starting with "- ") for the key features / specs that ARE in the seller's text.
3. End with the practical info if present (condition, what's included, dimensions, reason for selling).

FORMATTING — this goes straight into a PLAIN TEXT box the seller then edits, so markdown markers show up as literal characters: write plain prose only. No **bold**, no *italics*, no # headings, no backticks, no markdown links. Bullet lines start with "- " and nothing else.

Rules: keep paragraphs short and the language simple, so a buyer grasps the value in seconds. Use the item's natural keywords so it's easy to find in search, but never keyword-stuff. Aim for a complete but tight description — depth without padding (roughly 80–200 words is ideal; never pad to hit a length). Write in {language}. Never include a phone number or contact details. Return ONLY the rewritten description — no preamble, no heading like "Description:".

Seller's text:
"""{text}""""#
    )
}

#[cfg(test)]
#[path = "ai_rephrase_tests.rs"]
pub(super) mod tests;
