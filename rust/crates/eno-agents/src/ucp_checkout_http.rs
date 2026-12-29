//! `src/lib/ucp/checkout-http.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.
//!
//! The door of the checkout routes, in this order: the limits, the calling platform, the body, the key of the call. A business outcome is
//! HTTP 200 with UCP messages; a session of another platform, or none, is 404.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    extract::Request,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::mcp_read_capped::{header_text, read_capped};
use eno_core::cx::Cx;
use eno_db::Db;
use eno_guard::bare_500;
use js_compat::text::{trim, utf16_len};
use serde_json::{Value, json};

use crate::ucp_agent::{AgentCheck, CHECKOUT_VERSION, check_agent};
use crate::ucp_checkout::CheckoutFailure;
use crate::ucp_http::{Cors, MAX_BODY, json_body, plain_json, spent};
use crate::ucp_idempotency::{Outcome, Replied, idempotent, run_whole};

/// `UCP_CHECKOUT_CORS`.
const CORS: Cors = [
    (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    (
        header::ACCESS_CONTROL_ALLOW_METHODS,
        "GET, POST, PUT, OPTIONS",
    ),
    (
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        "Content-Type, UCP-Agent, Request-Id, Idempotency-Key, Authorization, Signature, Signature-Input, Content-Digest",
    ),
    (header::ACCESS_CONTROL_MAX_AGE, "86400"),
];

const REQUEST_ID: HeaderName = HeaderName::from_static("request-id");
const REPLAYED: HeaderName = HeaderName::from_static("idempotency-replayed");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Recoverable,
    Unrecoverable,
}

/// A UCP error body for checkout. An empty `path` is left out.
pub fn checkout_error(code: &str, content: &str, severity: Severity, path: Option<&str>) -> Value {
    let severity = match severity {
        Severity::Recoverable => "recoverable",
        Severity::Unrecoverable => "unrecoverable",
    };
    let mut message =
        json!({ "type": "error", "code": code, "content": content, "severity": severity });
    if let Some(path) = path.filter(|path| !path.is_empty()) {
        message["path"] = path.into();
    }
    json!({ "ucp": { "version": CHECKOUT_VERSION, "status": "error" }, "messages": [message] })
}

/// When a refused call may come again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limited {
    pub reset_sec: i32,
}

/// The checkout's budgets, one for REST and MCP. ⛔ The address first, the shared budget only when it passed: a refused call counts, too.
pub async fn checkout_limited(db: &Db, ip: &str) -> Option<Limited> {
    match spent(db, "ucp-chk-ip", ip, 120).await {
        None => spent(db, "ucp-chk-global", "all", 6000).await,
        refused => refused,
    }
}

/// A new session is a row that lives a day.
pub async fn create_limited(db: &Db, ip: &str, profile: &str) -> Option<Limited> {
    match spent(db, "ucp-chk-create-ip", ip, 30).await {
        None => spent(db, "ucp-chk-create-profile", profile, 120).await,
        refused => refused,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    Create,
    /// Reads no body.
    Read,
    /// Update and cancel.
    Change,
    /// Takes no key: it answers the session as it is now, never a stored answer.
    Complete,
}

/// What every answer carries.
struct Door {
    request_id: Option<HeaderValue>,
}

impl Door {
    fn new(headers: &HeaderMap) -> Self {
        let id = header_text(headers, "request-id").unwrap_or_default();
        // One character is one byte.
        let id: Vec<u8> = id
            .chars()
            .take(200)
            .flat_map(|c| u8::try_from(c).ok())
            .collect();
        let id = Some(id.trim_ascii()).filter(|id| !id.is_empty());
        let request_id = id.and_then(|id| HeaderValue::from_bytes(id).ok());
        Self { request_id }
    }

    fn answer(&self, status: u16, body: &Value) -> Response {
        let Ok(status) = StatusCode::from_u16(status) else {
            return bare_500();
        };
        let mut answer = plain_json(status, CORS, body);
        if let Some(id) = &self.request_id {
            answer.headers_mut().insert(REQUEST_ID, id.clone());
        }
        answer
    }

    fn limited(&self, limited: &Limited, content: &str) -> Response {
        let body = checkout_error("rate_limited", content, Severity::Recoverable, None);
        let mut answer = self.answer(429, &body);
        let wait = HeaderValue::from(limited.reset_sec);
        answer.headers_mut().insert(header::RETRY_AFTER, wait);
        answer
    }

    fn invalid(&self, status: u16, content: &str) -> Response {
        let severity = Severity::Unrecoverable;
        self.answer(
            status,
            &checkout_error("invalid_request", content, severity, None),
        )
    }

    /// The platform's profile, or the answer to a platform that cannot be served.
    fn admit(&self, agent: AgentCheck) -> Result<String, Response> {
        match agent {
            AgentCheck::Ok { profile } => Ok(profile),
            AgentCheck::RateLimited { content, reset_sec } => {
                Err(self.limited(&Limited { reset_sec }, &content))
            }
            AgentCheck::Refused {
                code,
                content,
                status,
            } => {
                // A slow or briefly broken profile server is worth a retry; the rest needs the platform to change something.
                let severity = if code == "profile_unreachable" {
                    Severity::Recoverable
                } else {
                    Severity::Unrecoverable
                };
                Err(self.answer(status, &checkout_error(code, &content, severity, None)))
            }
        }
    }
}

/// `ucpCheckout`: `run` gets the body and the platform's profile. It is awaited to its end when the visitor leaves.
pub(crate) async fn ucp_checkout<R>(
    cx: &Cx,
    ip: &str,
    request: Request,
    op: Op,
    run: impl FnOnce(Value, String) -> R,
) -> Response
where
    R: Future<Output = Outcome> + Send + 'static,
{
    let door = Door::new(request.headers());
    if let Some(limited) = checkout_limited(&cx.db, ip).await {
        return door.limited(&limited, "Too many requests; retry shortly.");
    }
    match door.admit(check_agent(cx, request.headers(), ip).await) {
        Ok(profile) => admitted(&cx.db, &door, ip, request, op, profile, run).await,
        Err(refused) => refused,
    }
}

/// Everything after the platform is known.
async fn admitted<R>(
    db: &Db,
    door: &Door,
    ip: &str,
    request: Request,
    op: Op,
    profile: String,
    run: impl FnOnce(Value, String) -> R,
) -> Response
where
    R: Future<Output = Outcome> + Send + 'static,
{
    if op == Op::Create
        && let Some(limited) = create_limited(db, ip, &profile).await
    {
        return door.limited(&limited, "Too many new checkouts; retry shortly.");
    }
    let (head, body) = request.into_parts();
    let raw = match op {
        Op::Read => String::new(),
        _ => match read_capped(&head.headers, body, MAX_BODY).await {
            Ok(Some(text)) => text,
            Ok(None) => {
                let content = format!("Request too large: at most {MAX_BODY} bytes.");
                return door.invalid(413, &content);
            }
            Err(_) => return bare_500(),
        },
    };
    let Some(body) = json_body(&raw) else {
        return door.invalid(400, "The body is not valid JSON.");
    };
    if matches!(op, Op::Read | Op::Complete) {
        let out = run_whole(db, run(body, profile)).await;
        return door.answer(out.status, &out.body);
    }
    let key = header_text(&head.headers, "idempotency-key").unwrap_or_default();
    let key = trim(&key);
    if key.is_empty() || utf16_len(key) > 255 {
        let content = "The Idempotency-Key header is required (at most 255 characters).";
        return door.invalid(400, content);
    }
    // ⛔ A key is per operation: the platform, the method and the path. The same key on two sessions must not replay the first one's answer.
    let scope = format!("{profile} {} {}", head.method, head.uri.path());
    let Replied { outcome, replayed } = idempotent(db, &scope, key, &raw, run(body, profile)).await;
    let mut answer = door.answer(outcome.status, &outcome.body);
    if replayed {
        let yes = HeaderValue::from_static("true");
        answer.headers_mut().insert(REPLAYED, yes);
    }
    answer
}

/// `runCheckout`'s answer to a failure of ours.
pub(crate) fn went_wrong() -> Outcome {
    let content = "Something went wrong on our side; retry.";
    Outcome {
        status: 500,
        body: checkout_error("internal_error", content, Severity::Recoverable, None),
        keep: true,
    }
}

/// How one operation went, the same for REST and MCP.
pub fn outcome(result: Result<Option<serde_json::Map<String, Value>>, CheckoutFailure>) -> Outcome {
    match result {
        Ok(Some(found)) => {
            let messages = found.get("messages").and_then(Value::as_array);
            // "Retry shortly" is never replayed: the retry runs again.
            let retry = messages
                .into_iter()
                .flatten()
                .any(|message| message["severity"] == "recoverable");
            Outcome {
                status: 200,
                body: Value::Object(found),
                keep: !retry,
            }
        }
        Ok(None) => {
            let content = "No checkout session with this id.";
            Outcome {
                status: 404,
                body: checkout_error("not_found", content, Severity::Unrecoverable, None),
                keep: true,
            }
        }
        Err(CheckoutFailure::Refused(r)) => Outcome {
            status: 200,
            body: checkout_error(r.code, r.message, Severity::Recoverable, Some(r.path)),
            keep: false,
        },
        Err(CheckoutFailure::Internal(error)) => {
            tracing::error!(%error, "ucp.checkout");
            went_wrong()
        }
    }
}

pub(crate) async fn checkout_options() -> Response {
    (StatusCode::NO_CONTENT, CORS).into_response()
}

#[cfg(test)]
#[path = "ucp_checkout_http_tests.rs"]
mod tests;
