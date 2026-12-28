//! `src/app/api/agent/identity/route.ts`; unit `area:agent#1`, note `area-agent-1.md`.
//!
//! An agent registers for the person whose email it knows. ⛔ The same 200 for any well-formed email: whether there is an account is told
//! to nobody, and only the signed-in person at `/oauth/agent` finds the request.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_core::cx::{Cx, Error};
use eno_guard::exports;
use serde_json::Value;

use crate::agent_identity_http::{
    agent_auth, agent_error, agent_json, agent_options, now, small_object,
};

pub fn routes() -> Router<Cx> {
    let route = exports().post(register).options(agent_options).done();
    Router::new().route(agent_auth::IDENTITY_PATH, route)
}

async fn register(State(cx): State<Cx>, request: Request) -> Response {
    let limit = ("agent-identity-ip", agent_auth::IDENTITY_RATE_PER_IP as i32);
    let too_many = "Too many registrations. Try again later.";
    let body = match small_object(&cx, request, limit, too_many).await {
        Ok(body) => body,
        Err(refusal) => return refusal,
    };
    let bad = StatusCode::BAD_REQUEST;
    if body.get("type").is_none_or(|kind| kind != "service_auth") {
        return agent_error(
            bad,
            "unsupported_identity_type",
            r#"Only "service_auth" is supported here (identity_types_supported in /.well-known/oauth-authorization-server)."#,
        );
    }
    let hint = body.get("login_hint").unwrap_or(&Value::Null);
    let Some(email) = agent_auth::normalise_email(hint) else {
        let message = "login_hint must be the email address of the eno account to connect.";
        return agent_error(bad, "invalid_request", message);
    };
    let db = cx.db.clone();
    let made =
        db.run_to_end(
            async move { agent_auth::register_service_auth(&cx, &email, now() as f64).await },
        );
    let made = made.await.unwrap_or_else(|error: Error| {
        tracing::error!(%error, op = "agent.identity", "an agent was not registered");
        None
    });
    match made {
        Some(registration) => agent_json(StatusCode::OK, registration),
        None => agent_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            "Registration is temporarily unavailable. Try again in a moment.",
        ),
    }
}
