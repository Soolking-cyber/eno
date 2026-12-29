//! `src/app/api/auth/apple/nonce/route.ts`; unit `area:auth#1`, note `area-auth-1.md`.
//!
//! `POST`: the first step of Apple's sign-in in the iOS app. The app gets the hash for its question to Apple; the value itself stays in an
//! httpOnly cookie, which `/api/auth/apple/native` spends.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Request, State},
    http::{
        HeaderValue, StatusCode,
        header::{CACHE_CONTROL, SET_COOKIE},
    },
    response::{IntoResponse, Response},
};
use eno_base::apple_signin::AppleFlag;
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ApiError, Json, Limit, RateLimiter, bare_500, code, exports};
use serde_json::json;

use super::handoff_claim::{is_from, is_production, thrown, visitor};
use crate::{
    apple_siwa::{
        APPLE_NONCE_COOKIE, APPLE_NONCE_PATH, APPLE_NONCE_TTL_S, Apple, AppleConfig,
        new_apple_nonce,
    },
    google_oauth::AuthOrigin,
    native_auth::{Visit, http_date},
};

/// It lets everybody pass when the database fails: nobody could sign in otherwise.
const LIMIT: Limit = Limit {
    bucket: "apple-nonce",
    max: 30,
    window_sec: 600,
    strict: false,
};

struct Kit {
    origin: AuthOrigin,
    /// Whether the app may show Apple's button.
    on: bool,
}

pub fn routes() -> Router<Cx> {
    let kept = Arc::<OnceLock<Kit>>::default();
    let post = async move |State(cx): State<Cx>, request: Request| {
        let kit = kept.get_or_init(|| Kit::new(&cx));
        let (visit, ip) = (Visit::new(&request), visitor(&request));
        nonce(&cx, kit, &visit, &ip).await
    };
    Router::new().route("/api/auth/apple/nonce", exports().post(post).done())
}

impl Kit {
    fn new(cx: &Cx) -> Self {
        let flag = AppleFlag::parse(cx.config.get("NEXT_PUBLIC_APPLE_SIGNIN"));
        let apple = Apple::new(AppleConfig::new(&cx.config, &flag), cx.fetch.clone());
        Self {
            origin: AuthOrigin::new(&cx.config),
            on: apple.native_bundle_id().is_some(),
        }
    }
}

async fn nonce(cx: &Cx, kit: &Kit, visit: &Visit, ip: &str) -> Response {
    let refused = |code, status| ApiError::new(code, status).into_response();
    let production = is_production(&cx.config);
    // Before the limit: another site must not use up that of its visitor.
    if production {
        let ours = kit.origin.canonical(&visit.headers, &visit.url);
        if !is_from(&visit.headers, &ours) {
            return refused(code!("bad_origin"), StatusCode::FORBIDDEN);
        }
    }
    if !cx.db.check(&LIMIT, ip).await.allowed {
        return refused(code!("rate_limited"), StatusCode::TOO_MANY_REQUESTS);
    }
    if !kit.on {
        return refused(code!("not_configured"), StatusCode::SERVICE_UNAVAILABLE);
    }
    let nonce = match new_apple_nonce() {
        Ok(nonce) => nonce,
        Err(error) => return thrown("apple/nonce", &error),
    };
    // Strict: only the page that asked for it sends it back, to the next step.
    let expires = http_date(DbTime::now().millis() + APPLE_NONCE_TTL_S * 1000);
    let secure = if production { "; Secure" } else { "" };
    let raw = nonce.raw;
    let cookie = HeaderValue::try_from(format!(
        "{APPLE_NONCE_COOKIE}={raw}; Path={APPLE_NONCE_PATH}; Expires={expires}; Max-Age={APPLE_NONCE_TTL_S}{secure}; HttpOnly; SameSite=strict"
    ));
    let Ok(cookie) = cookie else {
        return bare_500();
    };
    let never_kept = HeaderValue::from_static("private, no-store, max-age=0");
    let headers = [(CACHE_CONTROL, never_kept), (SET_COOKIE, cookie)];
    (headers, Json(json!({ "nonce": nonce.hashed }))).into_response()
}
