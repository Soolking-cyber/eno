//! `src/app/api/admin/ai-health/route.ts`; unit `area:admin-ai-health#1`, note `area-admin-ai-health-1.md`.
//!
//! Which AI settings are in effect, and with `?probe=1` a live call. Admins only, by the cookies. ⛔ No database: this is asked during an
//! outage. Every probe is a paid call. An upstream failure is a 200 that carries its message.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::header::SET_COOKIE;
use axum::response::{IntoResponse, Response};
use eno_ai::claude_first::{Ai, AiEnv, AiError, CallOpts, GenRequest};
use eno_ai::gemini::{GeminiClients, GeminiDiag, gemini_diag};
use eno_base::gemini_model::{GEMINI_MODEL, quick_thinking};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_guard::{ApiError, ClientIp, Json, only_get};
use eno_teachers::import_ai::ImportInput;
use js_compat::{text, url::parse_query};
use serde::Serialize;
use serde_json::{Map, Value, json};

const PROMPT: &str = "Reply with the single word OK.";
/// The tokens the answer to it needs, before the room for thinking.
const ANSWER_TOKENS: u32 = 12;
/// No person's data.
const SAMPLE_CV: &str = "Sam Example — ESL teacher at Example School, Hanoi, 2021 – present. CELTA, 2020. Bachelor of Arts, 2018.";
const NO_CLIENT: &str = "client_null — no project/credentials resolved";
const NO_VERTEX: &str =
    "client_null — no Vertex project/credentials (GEMINI_PROJECT + GEMINI_CREDENTIALS)";
/// In UTF-16 units.
const MAX_ERROR: usize = 240;
const MAX_TEXT: usize = 40;

/// What lives as long as the router: the AI clients and the client of the auth server, each made at the first request that needs it.
#[derive(Default)]
struct Kept {
    ai: OnceLock<GeminiClients>,
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
}

pub fn routes() -> Router<Cx> {
    let kept = Arc::<Kept>::default();
    let get = move |State(cx): State<Cx>, request: Request| {
        let kept = kept.clone();
        async move { handle(cx, &kept, request).await }
    };
    Router::new().route("/api/admin/ai-health", only_get(get))
}

async fn handle(cx: Cx, kept: &Kept, request: Request) -> Response {
    // Without an address or a key of the auth server TypeScript throws in `getAdmin()`.
    let Ok(Some(http)) = kept.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        tracing::error!(op = "route.unhandled", "no sign-in with these settings");
        return ApiError::internal().into_response();
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let (admin, cookies) = seam::admin(&cx, http, request.headers(), visitor).await;
    let mut response = if admin {
        let env = AiEnv::new(cx.config.clone());
        let clients = kept.ai.get_or_init(|| GeminiClients::new(env.clone()));
        let query = request.uri().query().unwrap_or_default();
        let primary = || clients.get_gemini();
        let vertex = || clients.get_gemini_vertex();
        Json(reply(gemini_diag(&env), primary, vertex, query).await).into_response()
    } else {
        ApiError::not_admin().into_response()
    };
    // A renewed or ended session goes on whatever is answered.
    for cookie in cookies {
        response.headers_mut().append(SET_COOKIE, cookie);
    }
    response
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Reply {
    #[serde(flatten)]
    diag: GeminiDiag,
    #[serde(skip_serializing_if = "Option::is_none")]
    probe: Option<Probe>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vertex_probe: Option<VertexProbe>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Probe {
    NoClient {
        ok: bool,
        error: &'static str,
    },
    Answered {
        ok: bool,
        ms: u64,
        model: String,
        text: String,
    },
    Failed {
        ok: bool,
        ms: u64,
        model: String,
        #[serde(rename = "httpCode")]
        http_code: Option<String>,
        error: String,
    },
}

#[derive(Serialize)]
#[serde(untagged)]
enum VertexProbe {
    NoClient {
        ok: bool,
        error: &'static str,
    },
    Read {
        ok: bool,
        ms: u64,
        model: String,
    },
    Failed {
        ok: bool,
        ms: u64,
        status: Option<u16>,
        error: String,
    },
}

/// The answer to an admin. `query` as it stands after the `?`; of a name given twice the first counts. A client is made only for
/// the probe that asks it.
async fn reply<'a>(
    diag: GeminiDiag,
    primary: impl FnOnce() -> Option<&'a Ai>,
    vertex: impl FnOnce() -> Option<&'a Ai>,
    query: &str,
) -> Reply {
    let params = parse_query(query);
    let param = |name: &str| {
        let found = params.iter().find(|(key, _)| key == name);
        found.map(|(_, value)| value.as_str())
    };
    let mut reply = Reply {
        diag,
        probe: None,
        vertex_probe: None,
    };
    if param("probe") != Some("1") {
        return reply;
    }
    if param("client") == Some("vertex") {
        reply.vertex_probe = Some(vertex_probe(vertex()).await);
    } else {
        let model = param("model").map(text::trim).filter(|m| !m.is_empty());
        let model = model.unwrap_or(GEMINI_MODEL);
        reply.probe = Some(plain_probe(primary(), model).await);
    }
    reply
}

fn millis(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// `String(e?.message || e).slice(0, 240)` is the start of this.
fn said(name: &str, message: String) -> String {
    if message.is_empty() {
        name.to_owned()
    } else {
        message
    }
}

/// The first match of `"code":\s*(\d+)`, its digits.
fn http_code(message: &str) -> Option<String> {
    message.match_indices("\"code\":").find_map(|(at, key)| {
        let rest = message
            .get(at + key.len()..)?
            .trim_start_matches(text::is_space);
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        Some(digits).filter(|digits| !digits.is_empty())
    })
}

/// The config of `quickThinking()`.
fn quick(model: &str) -> Map<String, Value> {
    let (thinking, max_tokens) = quick_thinking(model, ANSWER_TOKENS);
    Map::from_iter([
        ("thinkingConfig".to_owned(), json!(thinking)),
        ("maxOutputTokens".to_owned(), max_tokens.into()),
    ])
}

async fn plain_probe(ai: Option<&Ai>, model: &str) -> Probe {
    let Some(ai) = ai else {
        return Probe::NoClient {
            ok: false,
            error: NO_CLIENT,
        };
    };
    let request = GenRequest {
        model: model.to_owned(),
        contents: PROMPT.into(),
        config: quick(model),
    };
    let started = Instant::now();
    match ai.generate_content(&request, &CallOpts::default()).await {
        Ok(answer) => Probe::Answered {
            ok: true,
            ms: millis(started),
            model: request.model,
            text: text::utf16_truncate(text::trim(&answer.text), MAX_TEXT),
        },
        Err(error) => {
            let message = said(error.name(), error.to_string());
            Probe::Failed {
                ok: false,
                ms: millis(started),
                model: request.model,
                http_code: http_code(&message),
                error: text::utf16_truncate(&message, MAX_ERROR),
            }
        }
    }
}

/// `e.status`.
fn status_of(error: &AiError) -> Option<u16> {
    match error {
        AiError::Claude(e) => e.status,
        AiError::Gemini(e) => e.status,
        _ => None,
    }
}

/// The teacher CV reader's own path on a made-up CV.
async fn vertex_probe(ai: Option<&Ai>) -> VertexProbe {
    let Some(ai) = ai else {
        return VertexProbe::NoClient {
            ok: false,
            error: NO_VERTEX,
        };
    };
    let started = Instant::now();
    match seam::read_cv(ai, &ImportInput::Text(SAMPLE_CV.to_owned())).await {
        Ok(read) => VertexProbe::Read {
            ok: read.raw.get("isCv") == Some(&Value::Bool(true))
                && read.raw.get("jobs").is_some_and(Value::is_array),
            ms: millis(started),
            model: read.model,
        },
        Err((status, message)) => VertexProbe::Failed {
            ok: false,
            ms: millis(started),
            status,
            error: text::utf16_truncate(&message, MAX_ERROR),
        },
    }
}

/// `getAdmin()` and the CV reader of two other units.
mod seam {
    use std::net::IpAddr;

    use axum::http::{HeaderMap, HeaderValue};
    use eno_ai::claude_first::Ai;
    use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
    use eno_session::admin::Caller;
    use eno_teachers::import_ai::{
        ImportInput, ReadDocument, document_contents, read_teacher_document,
    };

    use super::{said, status_of};

    /// Whether the cookies are an admin's (`getAdmin()`), and the cookies the answer must set.
    pub(super) async fn admin(
        cx: &Cx,
        http: &SupabaseHttp,
        headers: &HeaderMap,
        visitor: Option<IpAddr>,
    ) -> (bool, Vec<HeaderValue>) {
        let caller = Caller::new(cx, http, headers, visitor);
        let admin = caller.admin().await.is_some();
        (admin, caller.take_set_cookies())
    }

    /// `readTeacherDocument(ai, documentContents(input))`; a failure as its status and message.
    pub(super) async fn read_cv(
        ai: &Ai,
        input: &ImportInput,
    ) -> Result<ReadDocument, (Option<u16>, String)> {
        let contents = document_contents(input).map_err(|e| (None, e.to_string()))?;
        read_teacher_document(ai, &contents)
            .await
            .map_err(|e| (status_of(&e), said(e.name(), e.to_string())))
    }
}

#[cfg(test)]
#[path = "ai_health_tests.rs"]
mod tests;
