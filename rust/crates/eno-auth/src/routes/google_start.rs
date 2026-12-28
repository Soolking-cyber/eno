//! `src/app/[lang]/auth/google/start/route.ts`; unit `area:page-_lang_#1`, note `area-page-_lang_-1.md`.
//!
//! `GET /auth/google/start`: to Google's screen, with our own client. ⛔ It never shows an error: whatever is missing, `g=fallback` has the
//! form start Supabase's sign-in instead.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, header::CACHE_CONTROL},
    response::Response,
};
use eno_base::url::safe_next_path;
use eno_core::cx::Cx;
use eno_guard::{bare_500, only_get};
use js_compat::{json, url::encode_component};
use serde_json::json;

use crate::{
    google_oauth::{AuthOrigin, GoogleOauth, TX_TTL_SECONDS, new_transaction, tx_cookie_name},
    native_auth::{Visit, keep_cookie, redirect},
};

pub fn routes() -> Router<Cx> {
    let kept = Arc::<OnceLock<_>>::default();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let new = || {
            let google = GoogleOauth::new(&cx.config, cx.fetch.clone());
            (AuthOrigin::new(&cx.config), google)
        };
        let (origin, google) = kept.get_or_init(new);
        start(origin, google, &Visit::new(&request))
    };
    Router::new().route("/auth/google/start", only_get(get))
}

fn start(origin: &AuthOrigin, google: &GoogleOauth, visit: &Visit) -> Response {
    let origin = origin.canonical(&visit.headers, &visit.url);
    let next = safe_next_path(visit.get("next"), &origin);
    let go = |to: &str| {
        let mut answer = redirect(to);
        let never_kept = HeaderValue::from_static("no-store");
        answer.headers_mut().insert(CACHE_CONTROL, never_kept);
        answer
    };
    let Ok(tx) = new_transaction() else {
        return bare_500();
    };
    let google = google
        .authorize_url(&tx, &origin)
        .filter(|_| google.configured());
    let Some(google) = google else {
        let next = encode_component(&next);
        return go(&format!("{origin}/signin?g=fallback&next={next}"));
    };
    let mut answer = go(&google);
    // ⛔ With these somebody could finish this sign-in in another browser: no script may read them.
    let tx_cookie =
        json!({ "s": tx.state, "n": tx.nonce_raw, "v": tx.code_verifier, "next": next });
    let Ok(tx_cookie) = json::stringify(&tx_cookie) else {
        return bare_500();
    };
    let secure = origin.starts_with("https://");
    let name = tx_cookie_name(&tx.state);
    keep_cookie(&mut answer, &name, &tx_cookie, TX_TTL_SECONDS, secure);
    answer
}
