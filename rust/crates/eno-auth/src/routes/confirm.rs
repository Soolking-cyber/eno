//! `src/app/[lang]/auth/confirm/route.ts`; unit `area:page-_lang_#1`, note `area-page-_lang_-1.md`.
//!
//! `GET /auth/confirm`: where the link in our own sign-in mail lands. The first GET spends its token, so HEAD is a 405 (decision 30).
//! ⛔ Every failure lands on the same address: another one would tell somebody who tries tokens which were nearly right.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Request, State},
    response::Response,
};
use eno_base::{log::Severity, url::safe_next_path};
use eno_core::cx::Cx;
use eno_guard::{bare_500, only_get, without_head};
use serde_json::json;

use crate::{
    auth_landing::auth_failure_path,
    link_signature::LinkKey,
    native_auth::{AuthConfig, Visit, redirect, to_its_end},
    session_jar::{AuthServer, JarError, SessionJar, say_failed},
};

pub fn routes() -> Router<Cx> {
    let kept = Arc::<OnceLock<_>>::default();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let new = || {
            let config = &cx.config;
            (
                AuthConfig::new(config),
                AuthServer::new(config),
                LinkKey::new(config),
            )
        };
        let (config, server, key) = kept.get_or_init(new).clone();
        let visit = Visit::new(&request);
        let db = cx.db.clone();
        to_its_end(&db, async move {
            confirm(&cx, &config, server.ok().flatten(), &key, &visit).await
        })
        .await
    };
    without_head(Router::new().route("/auth/confirm", only_get(get)))
}

async fn confirm(
    cx: &Cx,
    config: &AuthConfig,
    server: Option<AuthServer>,
    key: &LinkKey,
    visit: &Visit,
) -> Response {
    let Ok(origin) = visit.origin(config) else {
        return bare_500();
    };
    let next = safe_next_path(visit.get("next"), &origin);
    let failed = || redirect(&format!("{origin}{}", auth_failure_path(&next, "1")));
    // ⛔ Only the kinds we send mail for: nobody starts a `recovery` or an `email_change` here.
    let kind = visit
        .get("type")
        .filter(|kind| matches!(*kind, "magiclink" | "signup" | "email"));
    let (Some(token), Some(kind)) = (visit.get("token_hash"), kind) else {
        return failed();
    };
    // Only a link this server signed reaches the auth server.
    if !key.is_ours(token, kind, visit.get("sig")) {
        return failed();
    }
    let Some(server) = server else {
        return bare_500();
    };
    let mut jar = SessionJar::new(&server, &visit.headers);
    match jar.verify_otp(kind, token).await {
        Ok(signed_in) => {
            jar.finish(cx, &signed_in.user, &origin, &next, visit.address)
                .await
        }
        Err(JarError::Thrown) => bare_500(),
        Err(error) => {
            let message = "[auth/confirm] verifyOtp failed";
            say_failed(Severity::Warning, message, &error, json!({}));
            failed()
        }
    }
}
