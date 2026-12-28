//! `src/app/api/v1/status/route.ts`; unit `area:v1#2`, note `area-v1-2.md`.
//!
//! The one operation of the partner API without a credential. An agent finds every document from it, and sees the rate-limit headers on a
//! living answer before it has a key. It asks nothing whether it works: "ok" says that this server answers.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use eno_base::edition::Edition;
use eno_core::cx::Cx;
use eno_db::{DbTime, Window};
use eno_guard::{ClientIp, only_get};
use eno_oauth::{
    auth::{API_RATE_PER_MIN, API_RATE_WINDOW_SEC},
    discovery_links::{doc_paths, doc_url},
    respond::PartnerApi,
};
use serde_json::json;

/// Of one address. Not the budget of an API key: here nobody can be shut out by taking a key away.
const RATE_PER_MIN: i32 = 60;

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/v1/status", only_get(status))
}

/// Without `strict`: when the limiter fails, an agent must still learn how to talk to us.
pub(super) async fn status(
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ClientIp(ip)): Extension<ClientIp>,
) -> Response {
    let window = Window::minutes(1);
    let limit = grants
        .db
        .rate_limit("apiv1-status", &ip, RATE_PER_MIN, window);
    let rate = limit.await;
    let mut answer = if rate.success {
        let edition = Edition::Marketplace;
        let url = |path| doc_url(&reply.iss, path);
        let body = json!({
            "service": format!("{} Partner API", edition.site_name()),
            "edition": edition.as_str(),
            "api_version": "v1",
            "status": "ok",
            "time": DbTime::now(),
            "documentation": {
                "openapi": url(doc_paths::OPENAPI),
                "oauth_authorization_server": url("/.well-known/oauth-authorization-server"),
                "oauth_protected_resource": url(doc_paths::PROTECTED_RESOURCE),
                "developers": url(doc_paths::DEVELOPERS),
                "llms_txt": url("/llms.txt"),
                "api_catalog": url(doc_paths::API_CATALOG),
                "mcp": url(doc_paths::MCP),
                "versioning": url(doc_paths::VERSIONING),
            },
            "rate_limit": {
                "limit": rate.limit,
                "remaining": rate.remaining,
                "reset": rate.reset_sec,
                "window_seconds": rate.window_sec,
                "keyed_by": "ip",
                "authenticated": { "limit": API_RATE_PER_MIN, "window_seconds": API_RATE_WINDOW_SEC, "keyed_by": "api_key" },
            },
        });
        reply.ok(&body, Some(&rate), StatusCode::OK)
    } else {
        let message = "Too many requests to this endpoint. `Retry-After` says how long to wait.";
        let status = StatusCode::TOO_MANY_REQUESTS;
        reply.error(status, "rate_limited", message, Some(&rate))
    };
    // ⛔ The headers tell one caller's budget, so no cache may keep them for the next.
    let no_store = HeaderValue::from_static("no-store");
    answer.headers_mut().insert(header::CACHE_CONTROL, no_store);
    answer
}
