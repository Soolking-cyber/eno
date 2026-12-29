//! `src/app/api/auth/native-config/route.ts`; unit `area:auth#1`, note `area-auth-1.md`.
//!
//! `GET`: the auth server of this deployment and its public key, for the installed apps. The address stood in them once and went stale when
//! the server moved. ⛔ The answer is frozen, because installed apps cannot be changed, and never holds the secret key.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::{HeaderValue, StatusCode, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
};
use eno_core::cx::{Config, Cx};
use eno_guard::{ApiError, Json, code, only_get};
use serde_json::json;

pub fn routes() -> Router<Cx> {
    let get = async |State(cx): State<Cx>| native_config(&cx.config);
    Router::new().route("/api/auth/native-config", only_get(get))
}

fn native_config(config: &Config) -> Response {
    let url = config.get("NEXT_PUBLIC_SUPABASE_URL");
    let key = config.get("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY");
    let kept = |how| [(CACHE_CONTROL, HeaderValue::from_static(how))];
    let Some((url, key)) = url.zip(key) else {
        let status = StatusCode::SERVICE_UNAVAILABLE;
        let refusal = ApiError::new(code!("auth_not_configured"), status);
        return (kept("no-store"), refusal).into_response();
    };
    // Short: a new key or address reaches the apps within minutes.
    let answer = Json(json!({ "url": url, "anonKey": key }));
    (kept("public, max-age=300, s-maxage=300"), answer).into_response()
}
