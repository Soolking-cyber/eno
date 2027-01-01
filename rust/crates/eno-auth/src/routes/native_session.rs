//! `src/app/api/auth/native-session/route.ts`.
//!
//! `POST {access_token, refresh_token}`: the app has a session of its own, and its web pages need the same one as cookies. ⛔ The tokens come in the
//! body, never in the address, which logs keep. The auth server judges them, so nobody gets here what they do not have already.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{
    BodyFault, JSON_BODY_CAP, Json, Limit, RateLimiter, bare_500, exports, read_json_within,
};
use js_compat::value::truthy;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::handoff_claim::visitor;
use crate::{
    facebook_connect::hex,
    native_auth::to_its_end,
    session_jar::{AuthServer, JarError, SessionJar},
};

/// By the token: thousands of phones can share one address.
const PER_SESSION: Limit = Limit {
    bucket: "native-session",
    max: 30,
    window_sec: 300,
    strict: false,
};
const PER_ADDRESS: Limit = Limit {
    bucket: "native-session-ip",
    max: 600,
    window_sec: 300,
    strict: false,
};

pub fn routes() -> Router<Cx> {
    let kept = Arc::<OnceLock<Option<AuthServer>>>::default();
    let post = async move |State(cx): State<Cx>, request: Request| {
        let server = kept.get_or_init(|| AuthServer::new(&cx.config).ok().flatten());
        let (server, db) = (server.clone(), cx.db.clone());
        // A refresh token counts once.
        to_its_end(&db, async move {
            native_session(&cx, server.as_ref(), request).await
        })
        .await
    };
    Router::new().route("/api/auth/native-session", exports().post(post).done())
}

async fn native_session(cx: &Cx, server: Option<&AuthServer>, request: Request) -> Response {
    let headers = request.headers().clone();
    let ip = visitor(&request);
    let body = match read_json_within(request, JSON_BODY_CAP).await {
        // `null` too (decision 27).
        Ok(Value::Null) => return refuse(StatusCode::BAD_REQUEST, "invalid_body"),
        Ok(body) => body,
        Err(BodyFault::TooLarge) => {
            return refuse(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large");
        }
        Err(_) => return refuse(StatusCode::BAD_REQUEST, "invalid_body"),
    };
    let field = |name: &str| body.get(name).and_then(Value::as_str).unwrap_or_default();
    let (access, refresh) = (field("access_token"), field("refresh_token"));
    // Both: with an access token alone the session would end within the hour.
    if access.is_empty() || refresh.is_empty() {
        return refuse(StatusCode::BAD_REQUEST, "missing_tokens");
    }
    let key = hex(&Sha256::digest(access));
    for (limit, key) in [(&PER_SESSION, &key[..32]), (&PER_ADDRESS, &*ip)] {
        if !cx.db.check(limit, key).await.allowed {
            return refuse(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
        }
    }
    let Some(server) = server else {
        tracing::error!(
            path = "/api/auth/native-session",
            "no sign-in with these settings"
        );
        return bare_500();
    };
    let mut jar = SessionJar::new(server, &headers);
    let mut answer = match jar.set_session(access, refresh).await {
        Ok(user) if truthy(Some(&user)) => never_kept(StatusCode::OK, json!({ "ok": true })),
        Err(JarError::Thrown) => {
            tracing::error!(
                path = "/api/auth/native-session",
                "the auth server answered null"
            );
            bare_500()
        }
        Ok(_) | Err(JarError::Auth(_)) => refuse(StatusCode::UNAUTHORIZED, "invalid_session"),
    };
    // Also with a refusal: a session that the auth server has ended leaves the browser.
    jar.put_on(&mut answer);
    answer
}

fn refuse(status: StatusCode, why: &str) -> Response {
    never_kept(status, json!({ "error": why }))
}

fn never_kept(status: StatusCode, body: Value) -> Response {
    let no_store = [(CACHE_CONTROL, HeaderValue::from_static("no-store"))];
    (status, no_store, Json(body)).into_response()
}
