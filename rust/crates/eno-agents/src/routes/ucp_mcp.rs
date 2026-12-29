//! `src/app/api/ucp/mcp/route.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.
//!
//! UCP over MCP: one JSON-RPC message per request, answered as JSON; no session, no stream. The protocol is in `ucp_mcp.rs`.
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
use eno_db::DbError;
use eno_guard::{ClientIp, Json, bare_500, exports};
use eno_listings::semantic_rank::Engine;
use js_compat::text::utf16_truncate;
use serde_json::Value;

use crate::ucp_catalog::Catalog;
use crate::ucp_http::{Cors, MAX_BODY, spent};
use crate::ucp_mcp::{McpReply, PROTOCOLS, handle, limited_reply, rpc_error};

/// No credential exists on this server, so no origin can borrow one.
const CORS: Cors = [
    (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    (header::ACCESS_CONTROL_ALLOW_METHODS, "POST, OPTIONS"),
    (
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        "Content-Type, Accept, UCP-Agent, Idempotency-Key, Mcp-Session-Id, Mcp-Protocol-Version, Signature, Signature-Input, Content-Digest",
    ),
    (header::ACCESS_CONTROL_MAX_AGE, "86400"),
];

fn reply(said: McpReply) -> Response {
    let Ok(status) = StatusCode::from_u16(said.status) else {
        return bare_500();
    };
    let wait = said
        .retry_after
        .map(|sec| (header::RETRY_AFTER, sec.to_string()));
    let own = [(header::CACHE_CONTROL, "no-store")];
    let mut answer = (status, own, CORS, Json(said.body)).into_response();
    if let Some((name, sec)) = wait
        && let Ok(sec) = sec.parse()
    {
        answer.headers_mut().insert(name, sec);
    }
    answer
}

/// A refusal of the whole request.
fn refused(status: u16, code: i32, message: &str) -> Response {
    reply(rpc_error(&Value::Null, code, message, status, None))
}

async fn post<E: Engine>(
    cx: Cx,
    catalog: Arc<Catalog<E>>,
    ip: &str,
    headers: &HeaderMap,
    body: Body,
) -> Response {
    // Before the limiter, as TypeScript has it.
    let version = header_text(headers, "mcp-protocol-version").unwrap_or_default();
    if !version.is_empty() && !PROTOCOLS.contains(&version.as_str()) {
        let shown = utf16_truncate(&version, 40);
        return refused(
            400,
            -32600,
            &format!("Unsupported MCP-Protocol-Version: {shown}"),
        );
    }
    // Messages of any kind; a call of a tool also spends the budgets it shares with REST.
    if let Some(limited) = spent(&cx.db, "ucp-mcp-ip", ip, 600).await {
        return reply(limited_reply(&Value::Null, limited.reset_sec));
    }
    match read_capped(headers, body, MAX_BODY).await {
        Ok(Some(text)) => respond(cx, catalog, ip, &text).await,
        Ok(None) => {
            let message = format!("Request too large: at most {MAX_BODY} bytes.");
            refused(413, -32600, &message)
        }
        Err(_) => bare_500(),
    }
}

/// Everything after the body was read.
async fn respond<E: Engine>(cx: Cx, catalog: Arc<Catalog<E>>, ip: &str, text: &str) -> Response {
    let Ok(message) = js_compat::json::parse(text) else {
        return refused(400, -32700, "Parse error");
    };
    if message.is_array() {
        let said = "Send one message per request: batches are not supported.";
        return refused(400, -32600, said);
    }
    let id = message
        .get("id")
        .filter(|id| id.is_string() || id.is_number());
    let id = id.cloned().unwrap_or(Value::Null);
    let (db, ip) = (cx.db.clone(), ip.to_owned());
    // A task of its own: a visitor who leaves does not cut a checkout short, and a panic is answered.
    let whole = async move { Ok::<_, DbError>(handle(&cx, &catalog, &message, &ip).await) };
    match db.run_to_end(whole).await {
        Ok(Some(said)) => reply(said),
        Ok(None) => (StatusCode::ACCEPTED, CORS).into_response(),
        Err(error) => {
            tracing::error!(%error, "ucp.mcp");
            reply(rpc_error(&id, -32603, "Internal error", 500, None))
        }
    }
}

async fn get() -> Response {
    let body = rpc_error(
        &Value::Null,
        -32601,
        "GET not supported; use POST.",
        405,
        None,
    )
    .body;
    let own = [
        (header::CONTENT_TYPE, "application/json"),
        (header::ALLOW, "POST, OPTIONS"),
    ];
    (StatusCode::METHOD_NOT_ALLOWED, own, CORS, body.to_string()).into_response()
}

async fn options() -> Response {
    (StatusCode::NO_CONTENT, CORS).into_response()
}

pub fn routes<E: Engine>(catalog: Arc<Catalog<E>>) -> Router<Cx> {
    let post =
        async move |State(cx): State<Cx>,
                    Extension(ClientIp(ip)): Extension<ClientIp>,
                    headers: HeaderMap,
                    body: Body| { post(cx, catalog, &ip, &headers, body).await };
    let methods = exports().get(get).options(options).post(post).done();
    Router::new().route("/api/ucp/mcp", methods)
}

#[cfg(test)]
#[path = "ucp_routes_tests.rs"]
mod routes_tests;
#[cfg(test)]
#[path = "ucp_mcp_tests.rs"]
mod tests;
