//! `src/app/api/auth/handoff/open/route.ts`; unit `area:auth#1`, note `area-auth-1.md`.
//!
//! `POST {nonce, authUrl}`: an app begins a hand-off. Its Supabase client has made `authUrl` and holds the verifier, and the cookie set here
//! proves later that a pair is typed in the same app.
//!
//! ⛔ `/auth/escape` sends people to `authUrl`, so [`checked`] lets through what our own sign-in form makes and nothing else.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header::HOST},
    response::{IntoResponse, Response},
};
use eno_core::cx::{Config, Cx};
use eno_guard::{
    ApiError, BodyFault, ErrorCode, JSON_BODY_CAP, Json, Limit, RateLimiter, bare_500, code,
    exports, read_json_within,
};
use eno_session::auth_origin::{
    is_loopback_host, loopback_origin, server_auth_uses_request_origin,
};
use serde_json::{Value, json};
use url::Url;

use super::handoff_claim::{APP_URL, foreign, keep_nonce, thrown, visitor};
use crate::{
    facebook_connect::is_word,
    handoff::{Handoff, is_nonce},
    handoff_client::parse_handoff_via,
    native_auth::to_its_end,
};

/// It lets everybody pass when the database fails: nobody could sign in otherwise.
const LIMIT: Limit = Limit {
    bucket: "handoff-open",
    max: 20,
    window_sec: 600,
    strict: false,
};

pub fn routes() -> Router<Cx> {
    let post = async |State(cx): State<Cx>, request: Request| {
        let db = cx.db.clone();
        to_its_end(&db, async move { open(&cx, request).await }).await
    };
    Router::new().route("/api/auth/handoff/open", exports().post(post).done())
}

async fn open(cx: &Cx, request: Request) -> Response {
    let config = &cx.config;
    let local = local_origin(config, request.headers());
    // Before the limit: another site must not use up that of its visitor.
    if let Some(refusal) = foreign(config, request.headers(), local.as_deref()) {
        return refusal;
    }
    if !cx.db.check(&LIMIT, &visitor(&request)).await.allowed {
        let status = StatusCode::TOO_MANY_REQUESTS;
        return ApiError::new(code!("rate_limited"), status).into_response();
    }
    let body = match read_json_within(request, JSON_BODY_CAP).await {
        Ok(Value::Null) => return bare_500(),
        Ok(body) => body,
        Err(BodyFault::TooLarge) => return ApiError::too_large().into_response(),
        Err(_) => return bad(code!("bad_body")),
    };
    let text = |name: &str| body.get(name).and_then(Value::as_str);
    let nonce = text("nonce").filter(|nonce| is_nonce(nonce));
    let Some((nonce, url)) = nonce.zip(text("authUrl")) else {
        return bad(code!("bad_request"));
    };
    // To the letter as the form of the sign-in builds it, a slash at the end included.
    let app = config.get("NEXT_PUBLIC_APP_URL").unwrap_or(APP_URL);
    let page = local.as_deref().unwrap_or(app);
    let auth_server = config.get("NEXT_PUBLIC_SUPABASE_URL");
    let url = match checked(url, nonce, auth_server, page) {
        Ok(url) => url,
        Err(code) => return bad(code),
    };
    let handoff = Handoff::new(cx.db.clone(), config);
    if let Err(error) = handoff.open(nonce, url.as_str()).await {
        return thrown("handoff/open", &error);
    }
    let mut answer = Json(json!({ "ok": true })).into_response();
    keep_nonce(&mut answer, config, nonce);
    answer
}

fn bad(code: ErrorCode) -> Response {
    ApiError::new(code, StatusCode::BAD_REQUEST).into_response()
}

/// The page's own origin on a developer's machine. ⛔ Only with the setting and a loopback host, both: the visitor writes the host.
fn local_origin(config: &Config, headers: &HeaderMap) -> Option<String> {
    let host = headers.get(HOST)?.to_str().ok()?;
    let local = server_auth_uses_request_origin(config) && is_loopback_host(Some(host));
    local.then(|| loopback_origin(host))
}

/// The address as it is stored, or the word for the refusal.
///
/// - Our auth server and its `authorize`, whole: other hosts, ports and paths lead people away.
/// - No fragment, not even an empty one: it would go along through every redirect, with somebody's session in it.
/// - Google, with a PKCE challenge: without one the auth server puts the tokens themselves into the address it returns to.
/// - Back to our own callback, for this hand-off.
/// - Nothing else: the auth server hands every other name on to Google, `scopes` too.
fn checked(
    raw: &str,
    nonce: &str,
    auth_server: Option<&str>,
    page: &str,
) -> Result<Url, ErrorCode> {
    const NAMES: [&str; 4] = [
        "provider",
        "redirect_to",
        "code_challenge",
        "code_challenge_method",
    ];
    const BAD: ErrorCode = code!("bad_url");
    let url = Url::parse(raw).map_err(|_| BAD)?;
    let ours = auth_server.and_then(|server| Url::parse(server).ok());
    let ours = ours.is_some_and(|server| server.origin() == url.origin());
    // TypeScript lets a login pass, which the origin does not show. Our form writes none.
    let login = !url.username().is_empty() || url.password().is_some();
    if url.scheme() != "https" || !ours || login || url.path() != "/auth/v1/authorize" {
        return Err(code!("bad_url_host"));
    }
    if raw.contains('#') {
        return Err(BAD);
    }
    // Each exactly once.
    let mut said: [Option<String>; NAMES.len()] = Default::default();
    for (name, value) in url.query_pairs() {
        let at = NAMES.iter().position(|known| *known == name).ok_or(BAD)?;
        if said[at].replace(value.into_owned()).is_some() {
            return Err(BAD);
        }
    }
    let [Some(provider), Some(back), Some(challenge), Some(method)] = said else {
        return Err(BAD);
    };
    let is_challenge = (43..=128).contains(&challenge.len()) && is_word(&challenge);
    if provider != "google" || !is_challenge || !method.eq_ignore_ascii_case("s256") {
        return Err(BAD);
    }
    let rest = back.strip_prefix(&format!("{page}/auth/callback?handoff={nonce}"));
    let known = rest.is_some_and(|rest| {
        rest.is_empty() || parse_handoff_via(rest.strip_prefix("&via=")).is_some()
    });
    if known { Ok(url) } else { Err(BAD) }
}
