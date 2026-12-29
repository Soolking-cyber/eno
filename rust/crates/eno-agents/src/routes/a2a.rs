//! `src/app/api/a2a/route.ts`; unit `area:a2a#1`, note `area-a2a-1.md`.
//!
//! The A2A JSON-RPC endpoint the Agent Card names ([`crate::a2a_agent`] says what it answers). No sign-in. One request per
//! POST. The limits are those of the search MCP server's route, with buckets of its own.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

use axum::{
    Extension, Router,
    body::Body,
    extract::State,
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use eno_base::mcp_read_capped::{header_text, read_capped};
use eno_core::cx::Cx;
use eno_db::{Db, Window};
use eno_guard::{ClientIp, Json, exports};
use eno_listings::semantic_rank::Engine;
use eno_oauth::protected_resource::Site;
use serde_json::Value;

use crate::a2a_agent::{
    A2A_PATH, a2a_err, handle_a2a, requested_version, rpc_error, search_runner,
};
use crate::mcp_search_tools::SearchDeps;

const REQUESTS_PER_IP_PER_MIN: i32 = 300;
const CALLS_PER_IP_PER_MIN: i32 = 120;
/// Half the search MCP server's: A2A is the smaller door.
const CALLS_GLOBAL_PER_MIN: i32 = 1200;
const MAX_BODY_BYTES: usize = 32 * 1024;

/// No credential exists on this endpoint, so no origin can borrow one.
const CORS: [(header::HeaderName, &str); 4] = [
    (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    (header::ACCESS_CONTROL_ALLOW_METHODS, "POST, OPTIONS"),
    (
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        "Content-Type, A2A-Version, A2A-Extensions",
    ),
    (header::ACCESS_CONTROL_MAX_AGE, "86400"),
];

/// `rateLimit(name, key, limit, '1 m')`: whether this attempt may go on, and `resetSec`. It fails open.
trait Limiter: Send + Sync + 'static {
    fn limit(&self, name: &str, key: &str, limit: i32) -> impl Future<Output = (bool, i32)> + Send;
}

impl Limiter for Db {
    async fn limit(&self, name: &str, key: &str, limit: i32) -> (bool, i32) {
        let answer = self.rate_limit(name, key, limit, Window::minutes(1)).await;
        (answer.success, answer.reset_sec)
    }
}

fn json(status: StatusCode, body: Value) -> Response {
    let no_store = [(header::CACHE_CONTROL, "no-store")];
    (status, CORS, no_store, Json(body)).into_response()
}

/// A refusal before the request's id is known.
fn refused(status: StatusCode, code: i32, message: &str) -> Response {
    json(status, rpc_error(Value::Null, code, message))
}

struct Asked<'a> {
    ip: &'a str,
    headers: &'a HeaderMap,
    query: Option<&'a str>,
    body: Body,
}

async fn answer_post<L: Limiter, E: Engine>(
    limiter: &L,
    site: &Site,
    search: &SearchDeps<E>,
    asked: Asked<'_>,
) -> Response {
    let Asked {
        ip,
        headers,
        query,
        body,
    } = asked;
    // Before a byte of the body is read.
    let (allowed, reset_sec) = limiter.limit("a2a-ip", ip, REQUESTS_PER_IP_PER_MIN).await;
    if !allowed {
        let mut answer = refused(
            StatusCode::TOO_MANY_REQUESTS,
            a2a_err::INTERNAL,
            "Too many requests. Slow down.",
        );
        answer
            .headers_mut()
            .insert(header::RETRY_AFTER, reset_sec.into());
        return answer;
    }

    let parsed = match read_capped(headers, body, MAX_BODY_BYTES).await {
        Ok(Some(text)) => js_compat::json::parse(&text).ok(),
        Ok(None) => {
            let message = format!("Request too large: at most {MAX_BODY_BYTES} bytes.");
            let status = StatusCode::PAYLOAD_TOO_LARGE;
            return refused(status, a2a_err::INVALID_REQUEST, &message);
        }
        // A connection that broke, as a body that is not JSON.
        Err(_) => None,
    };
    let Some(body) = parsed else {
        let status = StatusCode::BAD_REQUEST;
        return refused(status, a2a_err::PARSE, "Invalid JSON payload");
    };
    if body.is_array() {
        return refused(
            StatusCode::BAD_REQUEST,
            a2a_err::INVALID_REQUEST,
            "Send one JSON-RPC request per POST.",
        );
    }

    // `get` finds nothing in a body that is no object.
    let id = body.get("id").filter(|id| id.is_string() || id.is_number());
    let id = id.cloned().unwrap_or(Value::Null);
    let version = match requested_version(headers, query, body.get("method")) {
        Ok(version) => version,
        Err(unsupported) => {
            let message = format!(
                "A2A version {unsupported} is not supported; this agent speaks 1.0 and 0.3."
            );
            let error = rpc_error(id, a2a_err::VERSION, &message);
            return json(StatusCode::BAD_REQUEST, error);
        }
    };

    let run = search_runner(search.clone(), move || async move {
        // ⛔ In order, not together: a call this address's own bucket refuses must not also spend the global one.
        limiter
            .limit("a2a-call-ip", ip, CALLS_PER_IP_PER_MIN)
            .await
            .0
            && limiter
                .limit("a2a-call-all", "all", CALLS_GLOBAL_PER_MIN)
                .await
                .0
    });
    match handle_a2a(&body, version, site, &run).await {
        Some(answer) => json(StatusCode::OK, answer),
        // A notification.
        None => (StatusCode::ACCEPTED, CORS).into_response(),
    }
}

async fn options() -> Response {
    (StatusCode::NO_CONTENT, CORS).into_response()
}

/// A browser lands on the developer page; anything else learns the method.
async fn get(State(cx): State<Cx>, headers: HeaderMap) -> Response {
    let vary = [(header::VARY, "Accept")];
    let accept = header_text(&headers, "accept").unwrap_or_default();
    if accept.contains("text/html") {
        let issuer = Site::from_config(&cx.config).issuer;
        let to = [(header::LOCATION, format!("{issuer}/developers#a2a"))];
        return (StatusCode::FOUND, CORS, to, vary).into_response();
    }
    let error = rpc_error(
        Value::Null,
        a2a_err::METHOD_NOT_FOUND,
        "Use POST with a JSON-RPC 2.0 request. The Agent Card is at /.well-known/agent-card.json.",
    );
    let allow = [(header::ALLOW, "POST, OPTIONS")];
    (allow, vary, json(StatusCode::METHOD_NOT_ALLOWED, error)).into_response()
}

fn routes_with<L: Limiter, E: Engine>(
    limiter: impl Fn(&Cx) -> L + Clone + Send + Sync + 'static,
    search: SearchDeps<E>,
) -> Router<Cx> {
    let post = move |State(cx): State<Cx>,
                     Extension(ClientIp(ip)): Extension<ClientIp>,
                     uri: Uri,
                     headers: HeaderMap,
                     body: Body| {
        let (limiter, search) = (limiter(&cx), search.clone());
        async move {
            let site = Site::from_config(&cx.config);
            let asked = Asked {
                ip: &ip,
                headers: &headers,
                query: uri.query(),
                body,
            };
            answer_post(&limiter, &site, &search, asked).await
        }
    };
    let methods = exports().get(get).options(options).post(post).done();
    Router::new().route(A2A_PATH, methods)
}

/// `/api/a2a`. `search` is what the search tools read, one for the process. The router needs [`ClientIp`] on each request,
/// which the guard puts there, and goes inside `as_next_sends`.
pub fn routes<E: Engine>(search: SearchDeps<E>) -> Router<Cx> {
    routes_with(|cx: &Cx| cx.db.clone(), search)
}

#[cfg(test)]
#[path = "a2a_tests.rs"]
mod tests;
