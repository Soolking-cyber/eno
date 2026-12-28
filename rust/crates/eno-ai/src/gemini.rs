//! `src/lib/gemini.ts`; unit `shared:lib#18`, note `shared-lib-18.md`.
//!
//! The Gemini client as `@google/genai` 3.12.0 speaks: the Developer API with a key, or Vertex AI with a service account. The
//! Cloud Run ADC login is not ported (decision 16). `aiEnabled` has no caller and is not ported.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

mod body;
mod http;

#[cfg(test)]
mod tests;

use crate::claude_first::{AiEnv, GeminiApi, GoogleGenAI, claude_configured, claude_first};
use eno_base::gemini_model::{CLAUDE_MODEL, GEMINI_MODEL, GEMINI_MODEL_FALLBACK};
use js_compat::{base64, json as js_json, text};
use serde::Serialize;
use serde_json::Value;
use std::sync::{Arc, OnceLock};

pub use http::GeminiHttp;

/// `geminiDiag()`: no key and no credential is in it. The field order is the answer's.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeminiDiag {
    pub claude_first: bool,
    pub model: &'static str,
    pub fallback_model: &'static str,
    pub auth_source: &'static str,
    pub project: Option<String>,
    pub project_source: &'static str,
    pub location: String,
    pub location_source: &'static str,
    pub cred_source: &'static str,
    /// The account's `client_email` as the credentials have it, `null`, or `"PARSE_ERROR"`.
    pub cred_service_account: Value,
    pub ai_assist_flag: Option<String>,
    pub client_ready: bool,
}

fn trimmed<'a>(env: &'a AiEnv, name: &str) -> Option<&'a str> {
    env.get(name).map(text::trim).filter(|v| !v.is_empty())
}

/// `GEMINI_CREDENTIALS`, else `GOOGLE_VERTEX_CREDENTIALS`, trimmed.
fn raw_credentials(env: &AiEnv) -> Option<&str> {
    trimmed(env, "GEMINI_CREDENTIALS").or_else(|| trimmed(env, "GOOGLE_VERTEX_CREDENTIALS"))
}

/// The service-account key: JSON text, or base64 of it.
fn parse_credentials(raw: &str) -> Option<Value> {
    let json = if raw.starts_with('{') {
        raw.to_owned()
    } else {
        String::from_utf8_lossy(&base64::decode_lenient(raw)).into_owned()
    };
    js_json::parse(&json).ok()
}

/// The `GEMINI_API_KEY` client if a key is set, else the Vertex one.
#[must_use]
pub fn gemini_primary(cfg: &AiEnv) -> Option<GeminiHttp> {
    match trimmed(cfg, "GEMINI_API_KEY") {
        Some(key) => GeminiHttp::developer(key),
        None => gemini_vertex(cfg),
    }
}

/// The Vertex AI client; never the `GEMINI_API_KEY` path.
#[must_use]
pub fn gemini_vertex(cfg: &AiEnv) -> Option<GeminiHttp> {
    // Not trimmed, as the client of the TypeScript reads them (the diagnosis trims).
    let project = cfg
        .get("GEMINI_PROJECT")
        .or_else(|| cfg.get("GOOGLE_VERTEX_PROJECT"))?;
    let location = cfg.get("GEMINI_LOCATION").unwrap_or("global");
    let raw = raw_credentials(cfg)?;
    let Some(credentials) = parse_credentials(raw) else {
        // The text is not logged: it may hold the key.
        tracing::error!("[gemini] client init failed: the credentials are not JSON");
        return None;
    };
    GeminiHttp::vertex(project, location, &credentials)
}

/// The two clients of `getGemini()` and `getGeminiVertex()`, built once each. The server keeps one for the life of the process.
#[derive(Debug, Default)]
pub struct GeminiClients {
    env: AiEnv,
    primary: OnceLock<Option<GoogleGenAI>>,
    vertex: OnceLock<Option<GoogleGenAI>>,
}

fn wrap(env: &AiEnv, client: Option<GeminiHttp>) -> Option<GoogleGenAI> {
    let client = client.map(|c| Arc::new(c) as Arc<dyn GeminiApi>);
    claude_first(env, client, CLAUDE_MODEL)
}

impl GeminiClients {
    #[must_use]
    pub fn new(env: AiEnv) -> Self {
        Self {
            env,
            primary: OnceLock::new(),
            vertex: OnceLock::new(),
        }
    }

    /// `getGemini()`: Claude first with the Gemini client as backup. `None` only without both.
    pub fn get_gemini(&self) -> Option<&GoogleGenAI> {
        self.primary
            .get_or_init(|| wrap(&self.env, gemini_primary(&self.env)))
            .as_ref()
    }

    /// `getGeminiVertex()`: the backup is Vertex or nothing, never the Developer API key.
    pub fn get_gemini_vertex(&self) -> Option<&GoogleGenAI> {
        self.vertex
            .get_or_init(|| wrap(&self.env, gemini_vertex(&self.env)))
            .as_ref()
    }
}

/// Which settings are in effect. `clientReady` is what `getGemini() !== null` answers for these settings.
#[must_use]
pub fn gemini_diag(cfg: &AiEnv) -> GeminiDiag {
    let g_project = trimmed(cfg, "GEMINI_PROJECT");
    let project = g_project.or_else(|| trimmed(cfg, "GOOGLE_VERTEX_PROJECT"));
    let location = trimmed(cfg, "GEMINI_LOCATION");
    let cred_service_account = match raw_credentials(cfg) {
        None => Value::Null,
        // Reading a property of `null` throws too.
        Some(raw) => match parse_credentials(raw) {
            None | Some(Value::Null) => "PARSE_ERROR".into(),
            Some(credentials) => credentials.get("client_email").cloned().unwrap_or_default(),
        },
    };
    GeminiDiag {
        claude_first: claude_configured(cfg),
        model: GEMINI_MODEL,
        fallback_model: GEMINI_MODEL_FALLBACK,
        auth_source: if trimmed(cfg, "GEMINI_API_KEY").is_some() {
            "GEMINI_API_KEY"
        } else if project.is_some() {
            "VERTEX_AI"
        } else {
            "none"
        },
        project: project.map(str::to_owned),
        project_source: match (g_project, project) {
            (Some(_), _) => "GEMINI_PROJECT",
            (None, Some(_)) => "GOOGLE_VERTEX_PROJECT",
            (None, None) => "none",
        },
        location: location.unwrap_or("global").to_owned(),
        location_source: if location.is_some() {
            "GEMINI_LOCATION"
        } else {
            "default(global)"
        },
        cred_source: if trimmed(cfg, "GEMINI_CREDENTIALS").is_some() {
            "GEMINI_CREDENTIALS"
        } else if trimmed(cfg, "GOOGLE_VERTEX_CREDENTIALS").is_some() {
            "GOOGLE_VERTEX_CREDENTIALS"
        } else {
            "none"
        },
        cred_service_account,
        ai_assist_flag: cfg.get("NEXT_PUBLIC_AI_ASSIST").map(str::to_owned),
        client_ready: claude_configured(cfg) || gemini_primary(cfg).is_some(),
    }
}
