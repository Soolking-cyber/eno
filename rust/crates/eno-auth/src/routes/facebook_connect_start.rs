//! `src/app/[lang]/auth/facebook/connect/start/route.ts`; unit `area:page-_lang_#1`, note `area-page-_lang_-1.md`.
//!
//! `GET /auth/facebook/connect/start`: from our settings to Facebook's dialog. `for=import` queues an import of the person's listings when
//! they come back. `native=1` is the iOS app, which cannot let Facebook into its web view: it gets the address as JSON and opens it itself,
//! but keeps the cookie, and only where the cookie is can the flow end.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, header::CACHE_CONTROL},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, bare_500, only_get};
use js_compat::{json, url::encode_component};
use serde_json::json;

use crate::{
    facebook::FacebookProbe,
    facebook_connect::{
        FB_TX_TTL_SECONDS, FacebookConnect, fb_tx_cookie_name, new_connect_state,
        new_pkce_verifier, pkce_challenge,
    },
    google_oauth::AuthOrigin,
    native_auth::{Visit, keep_cookie, redirect, to_its_end},
    session_jar::{AuthServer, SessionJar},
};

#[derive(Clone)]
struct Kit {
    origin: AuthOrigin,
    facebook: FacebookConnect,
    probe: FacebookProbe,
    server: Option<AuthServer>,
}

pub fn routes() -> Router<Cx> {
    let kept = Arc::<OnceLock<Kit>>::default();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let new = || Kit {
            origin: AuthOrigin::new(&cx.config),
            facebook: FacebookConnect::new(&cx.config, cx.fetch.clone()),
            probe: FacebookProbe::new(&cx.config, cx.fetch.clone()),
            server: AuthServer::new(&cx.config).ok().flatten(),
        };
        let kit = kept.get_or_init(new).clone();
        let visit = Visit::new(&request);
        let db = cx.db.clone();
        to_its_end(&db, async move { start(&cx, &kit, &visit).await }).await
    };
    Router::new().route("/auth/facebook/connect/start", only_get(get))
}

fn never_kept(mut answer: Response) -> Response {
    let value = HeaderValue::from_static("no-store");
    answer.headers_mut().insert(CACHE_CONTROL, value);
    answer
}

async fn start(cx: &Cx, kit: &Kit, visit: &Visit) -> Response {
    let origin = kit.origin.canonical(&visit.headers, &visit.url);
    let import = visit.get("for") == Some("import");
    let native = visit.get("native") == Some("1");
    let go = |to: &str| {
        if native {
            never_kept(Json(json!({ "to": to })).into_response())
        } else {
            redirect(to)
        }
    };
    let settings = "/dashboard/settings?tab=privacy";
    // ⛔ Only from our own page: a link on another site would be one tap away from adding whichever Facebook is open in this browser. An
    // old browser says nothing, and the rest of the flow still ties it to this one.
    let site = visit.headers.get("sec-fetch-site");
    if site.is_some_and(|site| site == "cross-site") {
        return go(&format!("{origin}{settings}"));
    }
    let failed = || go(&format!("{origin}{settings}&fb=failed"));
    // With sign-in by Facebook off, a connection could never be used.
    if !kit.facebook.configured() || !kit.probe.enabled().await {
        return failed();
    }
    let Some(server) = &kit.server else {
        return failed();
    };
    let mut jar = SessionJar::new(server, &visit.headers);
    let user = jar.claimed_user(cx).await;
    let mut answer = match user.map(|user| user.filter(|user| !user.is_empty())) {
        Err(_) => failed(),
        Ok(None) => {
            let back = if import {
                "/dashboard/listings?tab=facebook"
            } else {
                settings
            };
            go(&format!("{origin}/signin?next={}", encode_component(back)))
        }
        Ok(Some(user)) => {
            to_facebook(kit, &origin, &user, native, import, go).unwrap_or_else(failed)
        }
    };
    jar.put_on(&mut answer);
    answer
}

/// None without an app id.
fn to_facebook(
    kit: &Kit,
    origin: &str,
    user: &str,
    native: bool,
    import: bool,
    go: impl Fn(&str) -> Response,
) -> Option<Response> {
    let (Ok(state), Ok(verifier)) = (new_connect_state(native), new_pkce_verifier()) else {
        return Some(bare_500());
    };
    let facebook = kit
        .facebook
        .connect_url(&state, origin, &pkce_challenge(&verifier))?;
    let mut answer = never_kept(go(&facebook));
    // ⛔ The user ties the flow to this account. The verifier is nowhere else, so a code that is caught on its way back is worth nothing.
    let mut tx = json!({ "s": state, "u": user, "v": verifier });
    if import {
        tx["f"] = json!("import");
    }
    let tx = json::stringify(&tx).ok()?;
    let secure = origin.starts_with("https://");
    keep_cookie(
        &mut answer,
        &fb_tx_cookie_name(&state),
        &tx,
        FB_TX_TTL_SECONDS,
        secure,
    );
    Some(answer)
}
