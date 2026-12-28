//! `src/app/[lang]/auth/google/callback/route.ts`; unit `area:page-_lang_#1`, note `area-page-_lang_-1.md`.
//!
//! `GET /auth/google/callback`: Google's code becomes an ID token, and that a session of the auth server, as on every other way in.
//! ⛔ It never shows an error: whatever fails leads to the form with `g=fallback`, which starts Supabase's sign-in. ⛔ But who said no at
//! Google goes there without it, or they would be sent back to Google for ever.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Request, State},
    response::Response,
};
use eno_base::{log::Severity, url::safe_next_path};
use eno_core::cx::Cx;
use eno_guard::only_get;
use js_compat::url::encode_component;
use serde_json::json;

use crate::{
    facebook_connect::is_word,
    google_oauth::{AuthOrigin, ExchangeFailure, GoogleOauth, state_matches, tx_cookie_name},
    native_auth::{Visit, clear_cookie, read_tx, redirect, to_its_end},
    session_jar::{AuthServer, SessionJar, say, say_failed},
};

pub fn routes() -> Router<Cx> {
    let kept = Arc::<OnceLock<_>>::default();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let new = || {
            let google = GoogleOauth::new(&cx.config, cx.fetch.clone());
            (
                AuthOrigin::new(&cx.config),
                google,
                AuthServer::new(&cx.config),
            )
        };
        let (origin, google, server) = kept.get_or_init(new).clone();
        let visit = Visit::new(&request);
        let origin = origin.canonical(&visit.headers, &visit.url);
        let db = cx.db.clone();
        let work = async move {
            let exchange =
                async |code: &str, verifier: &str| google.exchange(code, &origin, verifier).await;
            callback(&cx, &origin, server.ok().flatten(), &visit, exchange).await
        };
        to_its_end(&db, work).await
    };
    Router::new().route("/auth/google/callback", only_get(get))
}

/// `exchange`: the ID token for Google's code and our verifier.
async fn callback(
    cx: &Cx,
    origin: &str,
    server: Option<AuthServer>,
    visit: &Visit,
    exchange: impl AsyncFnOnce(&str, &str) -> Result<String, ExchangeFailure>,
) -> Response {
    // Only the shape we make: it becomes the name of a cookie.
    let state = visit
        .get("state")
        .filter(|state| state.len() == 43 && is_word(state));
    let cookie = state.map(tx_cookie_name);
    // Before any way out, so that everybody comes back to the page they started from.
    let tx = cookie
        .as_ref()
        .map(|name| read_tx(&visit.headers, name))
        .unwrap_or_default();
    let next = safe_next_path(tx.get("next").map(String::as_str), origin);
    // Whatever happens, one try for each transaction.
    let burnt = |mut answer: Response| {
        if let Some(name) = &cookie {
            clear_cookie(&mut answer, name);
        }
        answer
    };
    let form = |how: &str| {
        let next = encode_component(&next);
        burnt(redirect(&format!("{origin}/signin?{how}next={next}")))
    };
    let fall_back = || form("g=fallback&");

    if visit.get("error").is_some() {
        return form("");
    }
    let (Some(code), Some(state)) = (visit.get("code"), state) else {
        return fall_back();
    };
    // ⛔ The whole of it: the name of the cookie holds only its beginning.
    if !state_matches(Some(state), tx.get("s").map(String::as_str)) {
        return fall_back();
    }
    let filled = |name: &str| tx.get(name).filter(|value| !value.is_empty());
    let (Some(nonce), Some(verifier)) = (filled("n"), filled("v")) else {
        return fall_back();
    };
    let Ok(id_token) = exchange(code, verifier).await else {
        return fall_back();
    };
    let Some(server) = server else {
        let message = "[auth] google callback threw after exchange:";
        say(Severity::Warning, message, json!({}));
        return fall_back();
    };
    let mut jar = SessionJar::new(&server, &visit.headers);
    match jar.sign_in_with_id_token("google", &id_token, nonce).await {
        Ok(signed_in) => burnt(
            jar.finish(cx, &signed_in.user, origin, &next, visit.address)
                .await,
        ),
        // ⚠️ Why, and never the code or the token.
        Err(error) => {
            let message = "[auth] google id_token rejected by supabase:";
            say_failed(Severity::Warning, message, &error, json!({}));
            fall_back()
        }
    }
}

#[cfg(test)]
#[path = "google_callback_tests.rs"]
mod tests;
