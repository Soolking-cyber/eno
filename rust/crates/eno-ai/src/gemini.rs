//! `src/lib/gemini.ts`; unit `shared:lib#18`, note `shared-lib-18.md`.
//!
//! The Gemini client as `@google/genai` 3.12.0 speaks to Vertex AI with a service account. The one route here that asks a model
//! never uses the Developer API, so that client, the settings diagnosis, streaming and token counts are not here. The Cloud Run
//! ADC login is not ported.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

mod body;
mod http;

#[cfg(test)]
mod tests;

use crate::claude_first::{AiEnv, GeminiApi, GoogleGenAI, claude_first};
use eno_base::gemini_model::CLAUDE_MODEL;
use js_compat::{base64, json as js_json, text};
use serde_json::Value;
use std::sync::{Arc, OnceLock};

pub use http::GeminiHttp;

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

/// The client of `getGeminiVertex()`, built once. The server keeps it for the life of the process.
#[derive(Debug, Default)]
pub struct GeminiClients {
    env: AiEnv,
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
            vertex: OnceLock::new(),
        }
    }

    /// `getGeminiVertex()`: the backup is Vertex or nothing, never the Developer API key.
    pub fn get_gemini_vertex(&self) -> Option<&GoogleGenAI> {
        self.vertex
            .get_or_init(|| wrap(&self.env, gemini_vertex(&self.env)))
            .as_ref()
    }
}
