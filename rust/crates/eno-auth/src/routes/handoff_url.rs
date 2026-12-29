//! `src/app/api/auth/handoff/url/route.ts`; unit `area:auth#1`, note `area-auth-1.md`.
//!
//! `GET ?h=<nonce>`: where the browser goes for this hand-off. The app may open a browser only while the visitor's tap lasts, so the browser
//! is there before the row is and asks until it is ready. Everybody with the nonce may know: `/auth/escape` leads them there too.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use serde_json::json;
use url::form_urlencoded;

use super::handoff_claim::thrown;
use crate::handoff::{Handoff, is_nonce};

pub fn routes() -> Router<Cx> {
    let get = async |State(cx): State<Cx>, request: Request| {
        url(&cx, request.uri().query().unwrap_or_default()).await
    };
    Router::new().route("/api/auth/handoff/url", only_get(get))
}

async fn url(cx: &Cx, query: &str) -> Response {
    let mut query = form_urlencoded::parse(query.as_bytes());
    let nonce = query.find(|(name, _)| name == "h");
    let url = match nonce.filter(|(_, nonce)| is_nonce(nonce)) {
        None => None,
        Some((_, nonce)) => {
            let handoff = Handoff::new(cx.db.clone(), &cx.config);
            match handoff.auth_url(&nonce).await {
                Ok(url) => url.filter(|url| !url.is_empty()),
                Err(error) => return thrown("handoff/url", &error),
            }
        }
    };
    let body = match url {
        Some(url) => json!({ "ready": true, "url": url }),
        None => json!({ "ready": false }),
    };
    let never_kept = HeaderValue::from_static("no-store");
    ([(CACHE_CONTROL, never_kept)], Json(body)).into_response()
}
