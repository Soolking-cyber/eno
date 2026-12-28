//! `src/app/api/agent/identity/claim/route.ts`; unit `area:agent#1`, note `area-agent-1.md`.
//!
//! A fresh code for a registration that is still open. The code before it stops working.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_core::cx::{Cx, Error};
use eno_guard::exports;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::agent_identity_http::{
    agent_auth, agent_error, agent_json, agent_options, now, small_object,
};

/// What [`agent_auth::reissue_attempt`] answers: `{ ok: true, body }`, or a refusal.
#[derive(Deserialize)]
#[serde(untagged)]
enum Reissued {
    Made {
        body: Value,
    },
    Refused {
        status: u16,
        error: String,
        message: String,
    },
}

pub fn routes() -> Router<Cx> {
    let route = exports().post(reissue).options(agent_options).done();
    Router::new().route(agent_auth::CLAIM_PATH, route)
}

async fn reissue(State(cx): State<Cx>, request: Request) -> Response {
    let most = agent_auth::IDENTITY_RATE_PER_IP as i32 * 2;
    let too_many = "Too many requests. Try again later.";
    let body = match small_object(&cx, request, ("agent-claim-ip", most), too_many).await {
        Ok(body) => body,
        Err(refusal) => return refusal,
    };
    let db = cx.db.clone();
    let made = db.run_to_end(async move { attempt(&cx, &body).await });
    made.await.unwrap_or_else(|error: Error| {
        tracing::error!(%error, op = "agent.claim", "an agent got no new code");
        agent_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            "Try again in a moment.",
        )
    })
}

async fn attempt(cx: &Cx, body: &Map<String, Value>) -> Result<Response, Error> {
    let field = |name| body.get(name).unwrap_or(&Value::Null);
    let (token, email) = (field("claim_token"), field("email"));
    let made = agent_auth::reissue_attempt(cx, token, email, now() as f64).await?;
    Ok(match serde_json::from_value(made)? {
        Reissued::Made { body } => agent_json(StatusCode::OK, body),
        Reissued::Refused {
            status,
            error,
            message,
        } => {
            let status = StatusCode::from_u16(status);
            let status = status.map_err(|error| Error::Other(error.to_string()))?;
            agent_error(status, &error, &message)
        }
    })
}
