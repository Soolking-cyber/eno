//! `src/app/api/well-known/oauth-authorization-server/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! RFC 8414: how to get a token here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use eno_oauth::{
    agent_auth::{CLAIM_GRANT, CLAIM_PATH, IDENTITY_PATH, JWT_BEARER_GRANT},
    oauth::SIGN_IN_SCOPES,
    protected_resource::Site,
};
use serde_json::{Value, json};

use super::well_known_ai_catalog::DOCUMENT;

fn metadata(site: &Site) -> Value {
    let url = |path: &str| format!("{}{path}", site.issuer);
    json!({
        "issuer": site.issuer,
        "token_endpoint": url("/api/v1/oauth/token"),
        "revocation_endpoint": url("/api/v1/oauth/revoke"),
        "revocation_endpoint_auth_methods_supported": ["none"],
        "protected_resources": [site.origin],
        "authorization_endpoint": url("/oauth/authorize"),
        "grant_types_supported": ["client_credentials", "authorization_code", "refresh_token", CLAIM_GRANT, JWT_BEARER_GRANT],
        "code_challenge_methods_supported": ["S256"],
        "client_id_metadata_document_supported": true,
        "authorization_response_iss_parameter_supported": true,
        "response_modes_supported": ["query"],
        "token_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post", "none"],
        "scopes_supported": SIGN_IN_SCOPES,
        "response_types_supported": ["code"],
        "service_documentation": url("/developers"),
        "agent_auth": {
            "skill": url("/auth.md"),
            "identity_endpoint": url(IDENTITY_PATH),
            "claim_endpoint": url(CLAIM_PATH),
            "identity_types_supported": ["service_auth"],
        },
    })
}

async fn get(State(cx): State<Cx>) -> Response {
    let site = Site::from_config(&cx.config);
    (DOCUMENT, Json(metadata(&site))).into_response()
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/well-known/oauth-authorization-server", only_get(get))
}
