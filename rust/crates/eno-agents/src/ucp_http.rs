//! `src/lib/ucp/http.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.
//!
//! The door of the catalog routes. Any agent may call: two limits, 64 KB, JSON only.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    body::Body,
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::mcp_read_capped::read_capped;
use eno_core::cx::Cx;
use eno_db::{Db, Window};
use eno_guard::bare_500;
use serde_json::{Value, json};

use crate::ucp_agent::CatalogError;
use crate::ucp_catalog::ucp_error;
use crate::ucp_checkout_http::Limited;

pub(crate) const MAX_BODY: usize = 64 * 1024;

pub(crate) type Cors = [(HeaderName, &'static str); 4];

/// `UCP_CORS`.
const CORS: Cors = [
    (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    (header::ACCESS_CONTROL_ALLOW_METHODS, "POST, OPTIONS"),
    (
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        "Content-Type, UCP-Agent, Request-Id, Idempotency-Key, Authorization",
    ),
    (header::ACCESS_CONTROL_MAX_AGE, "86400"),
];

/// A budget of one minute: `None` when the call may pass.
pub(crate) async fn spent(db: &Db, name: &str, key: &str, limit: i32) -> Option<Limited> {
    let counted = db.rate_limit(name, key, limit, Window::minutes(1)).await;
    let reset_sec = counted.reset_sec;
    (!counted.success).then_some(Limited { reset_sec })
}

/// The catalog's budgets, one for REST and MCP. The address first: a refused one spends nothing of the shared budget.
pub async fn catalog_limited(db: &Db, ip: &str) -> Option<Limited> {
    match spent(db, "ucp-ip", ip, 300).await {
        None => spent(db, "ucp-global", "all", 2400).await,
        refused => refused,
    }
}

/// `Response.json` with a content type of its own: without the character set.
pub(crate) fn plain_json(status: StatusCode, cors: Cors, body: &Value) -> Response {
    let Ok(text) = js_compat::json::stringify(body) else {
        return bare_500();
    };
    let own = [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    (status, own, cors, text).into_response()
}

/// A body as JSON; nothing but space is `{}`. `None`: not JSON.
pub(crate) fn json_body(text: &str) -> Option<Value> {
    if js_compat::text::trim(text).is_empty() {
        return Some(json!({}));
    }
    js_compat::json::parse(text).ok()
}

/// `ucpPost`: `run` gets the body.
pub(crate) async fn ucp_post<R>(
    cx: &Cx,
    ip: &str,
    headers: &HeaderMap,
    body: Body,
    capability: &str,
    run: impl FnOnce(Value) -> R,
) -> Response
where
    R: Future<Output = Result<Value, CatalogError>>,
{
    let refused = |status, code, content: &str| {
        plain_json(status, CORS, &ucp_error(capability, code, content))
    };
    if let Some(Limited { reset_sec }) = catalog_limited(&cx.db, ip).await {
        let content = "Too many requests; retry shortly.";
        let answer = refused(StatusCode::TOO_MANY_REQUESTS, "rate_limited", content);
        return ([(header::RETRY_AFTER, reset_sec.to_string())], answer).into_response();
    }
    let text = match read_capped(headers, body, MAX_BODY).await {
        Ok(Some(text)) => text,
        Ok(None) => {
            let content = format!("Request too large: at most {MAX_BODY} bytes.");
            return refused(StatusCode::PAYLOAD_TOO_LARGE, "invalid_request", &content);
        }
        Err(_) => return bare_500(),
    };
    let Some(body) = json_body(&text) else {
        let content = "The body is not valid JSON.";
        return refused(StatusCode::BAD_REQUEST, "invalid_request", content);
    };
    match run(body).await {
        Ok(found) => plain_json(StatusCode::OK, CORS, &found),
        Err(CatalogError::Request(e)) => refused(StatusCode::BAD_REQUEST, e.code, &e.message),
        Err(CatalogError::Internal(error)) => {
            tracing::error!(%error, "ucp.{capability}");
            let content = "Something went wrong on our side; retry.";
            refused(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", content)
        }
    }
}

pub(crate) async fn catalog_options() -> Response {
    (StatusCode::NO_CONTENT, CORS).into_response()
}

#[cfg(test)]
#[path = "ucp_http_tests.rs"]
pub(crate) mod tests;
