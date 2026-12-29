//! `src/app/api/v1/oauth/revoke/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! RFC 7009: an app hands back its refresh token when a person signs out, and with it the connection ends. What is no live token of that app
//! is a 200 as well (2.2): the answer tells nobody which tokens exist. ⛔ An access token is not ended one by one; it stops with its grant.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::{DbTime, Window};
use eno_guard::{BodyFault, ClientIp, JSON_BODY_CAP, Json, bare_500, exports, read_bytes};
use eno_oauth::{
    oauth::{TOKEN_RATE_PER_IP, looks_like_access_token},
    oauth_grant::Revoked,
    respond::PartnerApi,
};
use js_compat::json::parse_bytes;
use serde_json::{Map, Value, json};

use super::{oauth_authorize::Form, v1_listings::text_of};

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/v1/oauth/revoke", exports().post(post).done())
}

async fn post(api: PartnerApi, Extension(ip): Extension<ClientIp>, request: Request) -> Response {
    let mut answer = revoke(&api, &ip.0, request).await;
    if answer.status() != StatusCode::INTERNAL_SERVER_ERROR {
        let headers = answer.headers_mut();
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    }
    answer
}

fn refused(status: StatusCode, error: &str, description: &str) -> Response {
    let body = json!({ "error": error, "error_description": description });
    (status, Json(body)).into_response()
}

async fn revoke(PartnerApi { grants, .. }: &PartnerApi, ip: &str, request: Request) -> Response {
    let bad = |error: &str, why: &str| refused(StatusCode::BAD_REQUEST, error, why);
    let most = i32::try_from(TOKEN_RATE_PER_IP).unwrap_or(i32::MAX);
    let counted = grants
        .db
        .rate_limit("oauth-revoke", ip, most, Window::minutes(1));
    if !counted.await.success {
        let status = StatusCode::TOO_MANY_REQUESTS;
        let why = "Too many requests; try again in a minute.";
        return refused(status, "slow_down", why);
    }
    let kind = request.headers().get(header::CONTENT_TYPE);
    let kind = kind.map_or_else(Vec::new, |kind| kind.as_bytes().to_vec());
    let bytes = match read_bytes(request, JSON_BODY_CAP).await {
        Ok(bytes) => bytes,
        Err(BodyFault::TooLarge) => {
            let status = StatusCode::PAYLOAD_TOO_LARGE;
            return refused(status, "invalid_request", "Request body too large.");
        }
        Err(fault) => {
            tracing::error!(?fault, op = "oauth.revoke", "the body could not be read");
            return bare_500();
        }
    };
    let Some(body) = fields(&kind, &bytes) else {
        let why = "Send the token as application/x-www-form-urlencoded.";
        return bad("invalid_request", why);
    };
    let token = text_of(&body, "token");
    let client = text_of(&body, "client_id");
    if token.is_empty() {
        return bad("invalid_request", "token is required.");
    }
    // `token_type_hint` is only a hint (2.1), and the token says itself what it is.
    if !token.starts_with("eno_rt_") && looks_like_access_token(&token) {
        let why = "Access tokens are not revoked one by one; revoke the refresh token to end the connection.";
        return bad("unsupported_token_type", why);
    }
    if client.is_empty() {
        let status = StatusCode::UNAUTHORIZED;
        return refused(status, "invalid_client", "client_id is required.");
    }
    let now = DbTime::now().millis().div_euclid(1000);
    match grants.revoke_refresh(&token, &client, now).await {
        Ok(Revoked::WrongClient) => {
            let why = "This token was issued to another client.";
            bad("unauthorized_client", why)
        }
        Ok(Revoked::Revoked | Revoked::Unknown) => StatusCode::OK.into_response(),
        Err(error) => {
            tracing::error!(%error, op = "oauth.revoke", "a connection could not be ended");
            let status = StatusCode::SERVICE_UNAVAILABLE;
            let why = "Could not revoke right now; try again.";
            refused(status, "temporarily_unavailable", why)
        }
    }
}

/// A form, as the standard has it, or a JSON object. None for anything else.
fn fields(kind: &[u8], bytes: &[u8]) -> Option<Value> {
    if String::from_utf8_lossy(kind).contains("application/json") {
        return parse_bytes(bytes).ok().filter(Value::is_object);
    }
    let fields = Form::read(kind, bytes)?.fields().into_iter();
    // Of a name that comes twice the last one counts. A file as Bun writes it.
    let fields = fields.map(|(name, value)| {
        let value = value.unwrap_or_else(|| "[object Blob]".to_owned());
        (name, Value::from(value))
    });
    Some(fields.collect::<Map<_, _>>().into())
}
