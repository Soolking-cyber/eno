//! `src/app/api/mcp/docs/route.ts`; unit `area:mcp#1`, note `area-mcp-1.md`.
//!
//! The documentation MCP server: stateless JSON-RPC over POST, no sign-in. The tools are `docs-tools.ts`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Extension, Router,
    body::Body,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::mcp_read_capped::{header_text, read_capped};
use eno_core::cx::Cx;
use eno_db::Window;
use eno_guard::{ClientIp, Json, bare_500, exports};
use js_compat::text::utf16_truncate;
use serde_json::{Value, json};

use crate::mcp_docs_tools::{DocsTool, docs_tool_descriptors};
use crate::mcp_modern::LEGACY_VERSIONS;
use crate::routes::mcp_clients_grok::oauth;

const MAX_BODY_BYTES: usize = 65_536;
const MAX_BATCH: usize = 8;
/// Messages of one batch answered at the same time (DECISIONS 5).
const AT_ONCE: usize = 4;

const CORS: [(header::HeaderName, &str); 4] = [
    (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    (header::ACCESS_CONTROL_ALLOW_METHODS, "POST, OPTIONS"),
    (
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        "Content-Type, Mcp-Session-Id, Mcp-Protocol-Version",
    ),
    (header::ACCESS_CONTROL_MAX_AGE, "86400"),
];

fn result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn tool_error(id: &Value, code: &str, message: &str) -> Value {
    let text = json!({ "error": { "code": code, "message": message } }).to_string();
    result(
        id,
        json!({ "content": [{ "type": "text", "text": text }], "isError": true }),
    )
}

/// A refusal of the whole request, as `NextResponse.json` writes it.
fn refused(status: StatusCode, code: i32, message: &str) -> Response {
    (status, CORS, Json(error(&Value::Null, code, message))).into_response()
}

fn initialize(issuer: &str, asked: Option<&str>) -> Value {
    let version = asked
        .filter(|asked| LEGACY_VERSIONS.contains(asked))
        .unwrap_or("2025-11-25");
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": "eno.vn Docs",
            "title": "eno.vn Docs",
            "version": "1.0.0",
            "description": "Search and read eno.vn's documentation for agents and developers: the site, its APIs and MCP servers, authentication and rules. No sign-in.",
            "websiteUrl": format!("{issuer}/developers"),
            "icons": [{ "src": format!("{issuer}/icon-512.png"), "mimeType": "image/png", "sizes": ["512x512"] }],
        },
        "instructions": format!("Answer questions about eno.vn's interfaces from its own documents: search_docs to find the section, get_doc for a whole document. Cite the document's url. To search listings, use the listing search server at {issuer}/api/mcp/search."),
    })
}

/// What one message is answered with; `None` for a notification.
async fn answer(cx: &Cx, issuer: &str, ip: &str, message: &Value) -> Option<Value> {
    let id = message.get("id");
    let good_id = id.is_none_or(|id| id.is_string() || id.is_number() || id.is_null());
    let method = message.get("method").and_then(Value::as_str);
    let version = message.get("jsonrpc").and_then(Value::as_str);
    let (Some(method), Some("2.0"), true) = (method, version, good_id) else {
        let echoed = id.filter(|_| good_id).unwrap_or(&Value::Null);
        return Some(error(echoed, -32600, "Invalid Request"));
    };
    let id = id?;
    let params = message.get("params");
    if params.is_some_and(|params| !params.is_object() && !params.is_array()) {
        return Some(error(id, -32602, "Invalid params"));
    }
    let param = |name: &str| params.and_then(|params| params.get(name));
    Some(match method {
        "initialize" => {
            let asked = param("protocolVersion").and_then(Value::as_str);
            result(id, initialize(issuer, asked))
        }
        "ping" => result(id, json!({})),
        "tools/list" => result(id, json!({ "tools": docs_tool_descriptors() })),
        "tools/call" => {
            let name = param("name").and_then(Value::as_str).unwrap_or("");
            call(cx, issuer, ip, id, name, param("arguments")).await
        }
        _ => error(id, -32601, &format!("Method not found: {method}")),
    })
}

async fn call(
    cx: &Cx,
    issuer: &str,
    ip: &str,
    id: &Value,
    name: &str,
    arguments: Option<&Value>,
) -> Value {
    let Some(tool) = DocsTool::by_name(name) else {
        return error(id, -32602, &format!("Unknown tool: {name}"));
    };
    let argument = match tool.parse_args(arguments) {
        Ok(argument) => argument,
        Err(issues) => return tool_error(id, "invalid_input", &issues),
    };
    let minute = Window::minutes(1);
    let by_ip = cx.db.rate_limit("mcp-docs-call-ip", ip, 120, minute).await;
    // The shared budget is asked only for a call the caller's own one let through.
    let allowed = by_ip.success
        && cx
            .db
            .rate_limit("mcp-docs-call-all", "all", 1200, minute)
            .await
            .success;
    if !allowed {
        let message = "Too many requests right now. Wait a minute and try again.";
        return tool_error(id, "rate_limited", message);
    }
    match tool.call(cx, &argument, issuer).await {
        Ok(found) => match js_compat::json::stringify(&found) {
            Ok(text) => result(
                id,
                json!({ "content": [{ "type": "text", "text": text }], "structuredContent": found }),
            ),
            Err(failure) => {
                tracing::error!(name, error = %failure, "[mcp-docs] tool error");
                let message = "The docs could not be read. Try again shortly.";
                tool_error(id, "internal_error", message)
            }
        },
        Err(refusal) => tool_error(id, refusal.code, refusal.message),
    }
}

/// Everything after the body was read.
async fn respond(cx: &Cx, issuer: &str, ip: &str, text: &str) -> Response {
    let Ok(parsed) = js_compat::json::parse(text) else {
        return refused(StatusCode::BAD_REQUEST, -32700, "Parse error");
    };
    let (messages, batch) = match parsed {
        Value::Array(messages) => (messages, true),
        one => (vec![one], false),
    };
    if messages.is_empty() {
        return refused(
            StatusCode::BAD_REQUEST,
            -32600,
            "Invalid Request: empty batch",
        );
    }
    if messages.len() > MAX_BATCH {
        let count = messages.len();
        let message = format!("Batch too large: {count} messages, maximum {MAX_BATCH}.");
        return refused(StatusCode::BAD_REQUEST, -32600, &message);
    }
    let issuer: Arc<str> = issuer.into();
    let ip: Arc<str> = ip.into();
    let mut answers = Vec::new();
    let mut rest = messages.into_iter().peekable();
    while rest.peek().is_some() {
        let running: Vec<_> = rest
            .by_ref()
            .take(AT_ONCE)
            .map(|message| {
                let id = message.get("id");
                let id = id.filter(|id| id.is_string() || id.is_number());
                let id = id.cloned().unwrap_or(Value::Null);
                let (cx, issuer, ip) = (cx.clone(), Arc::clone(&issuer), Arc::clone(&ip));
                let task = tokio::spawn(async move { answer(&cx, &issuer, &ip, &message).await });
                (id, task)
            })
            .collect();
        for (id, task) in running {
            match task.await {
                Ok(answered) => answers.extend(answered),
                Err(failure) => {
                    tracing::error!(error = %failure, "[mcp-docs] message failed");
                    answers.push(error(&id, -32603, "Internal error"));
                }
            }
        }
    }
    if answers.is_empty() {
        return (StatusCode::ACCEPTED, CORS).into_response();
    }
    let body = if batch {
        Value::Array(answers)
    } else {
        answers.swap_remove(0)
    };
    (CORS, Json(body)).into_response()
}

async fn post(
    State(cx): State<Cx>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    // Before any limiter, as TypeScript has it.
    let version = header_text(&headers, "mcp-protocol-version").unwrap_or_default();
    if !version.is_empty() && !LEGACY_VERSIONS.contains(&version.as_str()) {
        let shown = utf16_truncate(&version, 40);
        let message = format!("Unsupported MCP-Protocol-Version: {shown}");
        return refused(StatusCode::BAD_REQUEST, -32600, &message);
    }
    let minute = Window::minutes(1);
    let limit = cx.db.rate_limit("mcp-docs-ip", &ip, 600, minute).await;
    if !limit.success {
        let body = error(&Value::Null, -32001, "Too many requests. Slow down.");
        let own = [
            (header::CONTENT_TYPE, "application/json".to_owned()),
            (header::RETRY_AFTER, limit.reset_sec.to_string()),
        ];
        let status = StatusCode::TOO_MANY_REQUESTS;
        return (status, CORS, own, body.to_string()).into_response();
    }
    match read_capped(&headers, body, MAX_BODY_BYTES).await {
        Ok(Some(text)) => respond(&cx, oauth(&cx).issuer(), &ip, &text).await,
        Ok(None) => {
            let message = format!("Request too large: at most {MAX_BODY_BYTES} bytes.");
            refused(StatusCode::PAYLOAD_TOO_LARGE, -32600, &message)
        }
        Err(_) => bare_500(),
    }
}

/// Stateless, so no stream. A person with a browser gets the developer page. `Accept` is read as it is written, case and all.
async fn get(State(cx): State<Cx>, headers: HeaderMap) -> Response {
    let accept = header_text(&headers, "accept").unwrap_or_default();
    let vary = (header::VARY, "Accept".to_owned());
    if accept.contains("text/html") && !accept.contains("text/event-stream") {
        let to = (
            header::LOCATION,
            format!("{}/developers", oauth(&cx).issuer()),
        );
        return (StatusCode::FOUND, CORS, [to, vary]).into_response();
    }
    let body = error(&Value::Null, -32601, "GET not supported; use POST.");
    let own = [
        (header::CONTENT_TYPE, "application/json".to_owned()),
        (header::ALLOW, "POST, OPTIONS".to_owned()),
        vary,
    ];
    (StatusCode::METHOD_NOT_ALLOWED, CORS, own, body.to_string()).into_response()
}

async fn options() -> Response {
    (StatusCode::NO_CONTENT, CORS).into_response()
}

pub fn routes() -> Router<Cx> {
    let methods = exports().get(get).options(options).post(post).done();
    Router::new().route("/api/mcp/docs", methods)
}

#[cfg(test)]
#[path = "mcp_docs_tests.rs"]
pub(crate) mod tests;
