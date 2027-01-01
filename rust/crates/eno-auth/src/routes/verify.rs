//! `src/app/api/auth/verify/route.ts`: the door in front of the auth server's `/verify`. nginx sends `POST https://sb.eno.vn/auth/v1/verify` here
//! (infra/vn-node/nginx/eno.conf), so the site, the apps and every older app pass it.
//!
//! It counts attempts for each account, whatever address they come from and however often a new code is sent, and before that for each
//! address. The count is on what was typed, so a refusal says nothing about whether there is such an account.
//!
//! ⛔ Only an address and its code: a `token_hash` names no account and could not be counted. ⛔ The auth server gets a body made here, never the
//! visitor's bytes: it reads names in any case and takes the last of two, so it could check another account than the one counted here.
//!
//! The answers have the auth server's own form and the gateway's CORS headers, which the browser and the apps read.
#![warn(unused, clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{
        HeaderMap, HeaderName, HeaderValue, StatusCode,
        header::{
            ACCESS_CONTROL_ALLOW_CREDENTIALS, ACCESS_CONTROL_ALLOW_ORIGIN,
            ACCESS_CONTROL_EXPOSE_HEADERS, CACHE_CONTROL, RETRY_AFTER, VARY,
        },
    },
    response::{IntoResponse, Response},
};
use eno_core::{cx::Cx, supabase_server_fetch::SUPABASE_INTERNAL_ORIGIN};
use eno_fetch::{Bounds, Call, Failure, Fetch, HangUp, Redirects};
use eno_guard::{
    ApiError, BodyFault, JSON_BODY_CAP, Json, Limit, RateLimiter, exports, read_json_within,
};
use js_compat::text::{to_lower_case, trim, utf16_len};
use serde_json::{Value, json};

use super::handoff_claim::visitor;
use crate::native_auth::to_its_end;

/// First: a run over many accounts gets no new budget from each of them. Refuses when the database fails.
const PER_ADDRESS: Limit = Limit {
    bucket: "auth-verify-ip",
    max: 60,
    window_sec: 900,
    strict: true,
};
/// Attempts, not failures: counted before the auth server is asked, so tries at the same moment leave no gap.
const PER_ACCOUNT: Limit = Limit {
    bucket: "auth-verify-account",
    max: 10,
    window_sec: 3600,
    strict: true,
};
const BY_PHONE: [&str; 2] = ["sms", "phone_change"];
const BY_EMAIL: [&str; 6] = [
    "email",
    "magiclink",
    "signup",
    "recovery",
    "invite",
    "email_change",
];
const TO_THE_SERVER: [&str; 5] = [
    "apikey",
    "authorization",
    "x-client-info",
    "x-supabase-api-version",
    "user-agent",
];
const TO_THE_VISITOR: [&str; 7] = [
    "content-type",
    "x-sb-error-code",
    "x-supabase-api-version",
    "access-control-allow-origin",
    "access-control-allow-credentials",
    "access-control-expose-headers",
    "vary",
];
/// nginx moves the page's `Origin` here. Any page may ask: no cookie is read.
const PAGE: &str = "x-eno-origin";
/// In UTF-16 units.
const LONGEST_ACCOUNT: usize = 254;
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(20), 1024 * 1024);

pub fn routes() -> Router<Cx> {
    routes_to(SUPABASE_INTERNAL_ORIGIN)
}

/// `gateway`: where the auth server is. ⛔ Never its public address, which leads back here.
pub(super) fn routes_to(gateway: &str) -> Router<Cx> {
    let fetch = Fetch::inside(HangUp::Fails, &[gateway]);
    let gateway: Arc<str> = gateway.into();
    let post = async move |State(cx): State<Cx>, request: Request| {
        let (fetch, gateway, db) = (fetch.clone(), Arc::clone(&gateway), cx.db.clone());
        // A code counts once, whether or not the visitor waits for the answer.
        let work = async move { verify(&cx, fetch.as_ref().ok(), &gateway, request).await };
        to_its_end(&db, work).await
    };
    Router::new().route("/api/auth/verify", exports().post(post).done())
}

/// What the visitor typed, as it is counted and as the auth server gets it.
struct Attempt {
    kind: String,
    code: String,
    by_phone: bool,
    account: String,
}

impl Attempt {
    fn read(body: &Value) -> Option<Self> {
        let field = |name: &str| body.get(name).and_then(Value::as_str).map_or("", trim);
        let (kind, code) = (field("type"), field("token"));
        let by_phone = BY_PHONE.contains(&kind);
        let account = if by_phone {
            let digits = field("phone").chars().filter(char::is_ascii_digit);
            digits.collect()
        } else {
            to_lower_case(field("email"))
        };
        let good = (by_phone || BY_EMAIL.contains(&kind))
            && (6..=10).contains(&code.len())
            && code.bytes().all(|digit| digit.is_ascii_digit())
            && !account.is_empty()
            && utf16_len(&account) <= LONGEST_ACCOUNT;
        good.then(|| Self {
            kind: kind.to_owned(),
            code: code.to_owned(),
            by_phone,
            account,
        })
    }

    fn body(&self) -> Value {
        let whose = if self.by_phone { "phone" } else { "email" };
        json!({ "type": self.kind, "token": self.code, whose: self.account })
    }
}

async fn verify(cx: &Cx, fetch: Option<&Fetch>, gateway: &str, request: Request) -> Response {
    let headers = request.headers().clone();
    let page = joined(&headers, PAGE);
    let page = page.as_ref();
    let ip = visitor(&request);
    let body = match read_json_within(request, JSON_BODY_CAP).await {
        Ok(body) => body,
        Err(BodyFault::TooLarge) => return ApiError::too_large().into_response(),
        Err(_) => {
            let text = "Could not parse request body as JSON";
            return refuse(page, StatusCode::BAD_REQUEST, "bad_json", text);
        }
    };
    let Some(attempt) = Attempt::read(&body) else {
        let text = "Verify requires an address, its code and a type";
        return refuse(page, StatusCode::BAD_REQUEST, "validation_failed", text);
    };
    for (limit, key) in [(&PER_ADDRESS, &*ip), (&PER_ACCOUNT, &*attempt.account)] {
        let verdict = cx.db.check(limit, key).await;
        if !verdict.allowed {
            let (status, text) = (StatusCode::TOO_MANY_REQUESTS, "Request rate limit reached");
            let mut answer = refuse(page, status, "over_request_rate_limit", text);
            let wait = HeaderValue::from(verdict.reset_sec);
            answer.headers_mut().insert(RETRY_AFTER, wait);
            return answer;
        }
    }
    let nobody = |text| {
        let status = StatusCode::SERVICE_UNAVAILABLE;
        refuse(page, status, "unexpected_failure", text)
    };
    let inside = cx.config.get("SUPABASE_INTERNAL_FETCH") == Some("true");
    let Some(fetch) = fetch.filter(|_| inside) else {
        return nobody("Sign-in is not available here");
    };
    let mut call = Call::post(format!("{gateway}/auth/v1/verify"))
        .json(&attempt.body())
        .redirects(Redirects::HandBack);
    let passed = TO_THE_SERVER
        .iter()
        .map(|name| (*name, joined(&headers, name)));
    for (name, value) in passed.chain([("origin", page.cloned())]) {
        if let Some(value) = value {
            call = call.secret(name, value);
        }
    }
    // The auth server keeps it with the session.
    call = call.header("x-forwarded-for", &ip);
    match ask(fetch, call).await {
        Ok(answer) => answer,
        Err(failure) => {
            tracing::error!(op = "auth.verify", %failure);
            nobody("Sign-in did not answer")
        }
    }
}

/// The auth server's own answer, whatever it says.
async fn ask(fetch: &Fetch, call: Call) -> Result<Response, Failure> {
    let reply = fetch.send(call, BOUNDS).await?;
    let status = StatusCode::from_u16(reply.status()).unwrap_or(StatusCode::BAD_GATEWAY);
    let passed = TO_THE_VISITOR.iter().filter_map(|name| {
        let value = joined(reply.headers(), name)?;
        Some((HeaderName::from_static(name), value))
    });
    let mut headers: HeaderMap = passed.collect();
    // It carries a session.
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let mut answer = Response::new(Body::from(reply.text().await?));
    *answer.status_mut() = status;
    *answer.headers_mut() = headers;
    Ok(answer)
}

/// `headers.get(name)`: several values as one. An empty one counts as none.
fn joined(headers: &HeaderMap, name: &str) -> Option<HeaderValue> {
    let values: Vec<_> = headers
        .get_all(name)
        .iter()
        .map(HeaderValue::as_bytes)
        .collect();
    let value = values.join(&b", "[..]);
    let value = Some(value).filter(|value| !value.is_empty())?;
    HeaderValue::from_bytes(&value).ok()
}

/// A refusal of our own in the form of the auth server's.
fn refuse(page: Option<&HeaderValue>, status: StatusCode, code: &str, text: &str) -> Response {
    let body = json!({ "code": status.as_u16(), "error_code": code, "msg": text });
    let mut answer = (status, Json(body)).into_response();
    let headers = answer.headers_mut();
    if let Some(page) = page {
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, page.clone());
        let yes = HeaderValue::from_static("true");
        headers.insert(ACCESS_CONTROL_ALLOW_CREDENTIALS, yes);
        headers.insert(ACCESS_CONTROL_EXPOSE_HEADERS, HeaderValue::from_static("*"));
    }
    headers.insert(VARY, HeaderValue::from_static("Origin"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    answer
}
