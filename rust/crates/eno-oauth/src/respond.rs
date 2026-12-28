//! `src/lib/api/respond.ts`; unit `area:v1#2`, note `area-v1-2.md`.
//!
//! The answers of the partner API. A success is the data itself, a refusal `{ "error": { "code", "message" } }`: another envelope and other
//! codes than those of [`eno_guard::ApiError`].
#![warn(unused, clippy::all, clippy::todo)]

use std::{fmt::Display, sync::Arc};

use axum::{
    extract::FromRequestParts,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::RateLimit;
use eno_guard::{Json, bare_500};
use serde::Serialize;
use serde_json::json;

use crate::{
    auth::{ApiRefusal, AuthChallenge, ChallengeError},
    discovery_links::{api_link_header, bearer_challenge},
    oauth::{OAuth, random_uuid},
    oauth_grant::Grants,
};

const X_REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

/// `X-RateLimit-*`, which partners read already, and the two fields of the draft of the IETF, from which any client learns the window too.
/// ⛔ Only for the partner API and the MCP server: a header for one caller does not belong on an answer that is cached for all.
#[must_use]
pub fn rate_limit_headers(rate: &RateLimit) -> [(HeaderName, HeaderValue); 4] {
    let RateLimit {
        limit,
        remaining,
        reset_sec,
        window_sec,
        ..
    } = rate;
    [
        ("x-ratelimit-limit", limit.to_string()),
        ("x-ratelimit-remaining", remaining.to_string()),
        (
            "ratelimit",
            format!("limit={limit}, remaining={remaining}, reset={reset_sec}"),
        ),
        ("ratelimit-policy", format!("{limit};w={window_sec}")),
    ]
    .map(|(name, value)| (HeaderName::from_static(name), written(value)))
}

/// Of our own numbers, addresses and scopes, so always one a header can hold.
fn written(value: String) -> HeaderValue {
    HeaderValue::try_from(value).unwrap_or(HeaderValue::from_static(""))
}

/// `X-Request-Id`, and the four of [`rate_limit_headers`] where something was counted.
pub(crate) fn mark(headers: &mut HeaderMap, rate: Option<&RateLimit>) {
    headers.insert(X_REQUEST_ID, written(random_uuid().to_string()));
    headers.extend(rate.into_iter().flat_map(rate_limit_headers));
}

/// Writes the answers of `/api/v1`: with a request id, the links to the documents, and the budget where a limiter ran.
#[derive(Clone, Debug)]
pub struct PartnerReply {
    /// [`OAuth::issuer`]
    pub iss: Arc<str>,
}

impl PartnerReply {
    /// `apiOk`
    pub fn ok<T: Serialize>(
        &self,
        data: &T,
        rate: Option<&RateLimit>,
        status: StatusCode,
    ) -> Response {
        let mut answer = (status, Json(data)).into_response();
        mark(answer.headers_mut(), rate);
        let links = written(api_link_header(&self.iss));
        answer.headers_mut().insert(header::LINK, links);
        answer
    }

    /// `apiError`. `Retry-After` only on a 429: nothing else gets better by asking the same again.
    pub fn error(
        &self,
        status: StatusCode,
        code: &str,
        message: &str,
        rate: Option<&RateLimit>,
    ) -> Response {
        let body = json!({ "error": { "code": code, "message": message } });
        let mut answer = self.ok(&body, rate, status);
        if let (StatusCode::TOO_MANY_REQUESTS, Some(rate)) = (status, rate) {
            let seconds = HeaderValue::from(rate.reset_sec);
            answer.headers_mut().insert(header::RETRY_AFTER, seconds);
        }
        answer
    }

    /// `apiAuthError`: the answer to a caller whom [`crate::auth::resolve_api_key`] refused. ⛔ Every 401 names the way to a credential in
    /// `WWW-Authenticate` (RFC 9110, 15.5.2), and so does a 403 for a missing scope (RFC 6750, 3.1).
    #[must_use]
    pub fn refused(&self, refusal: &ApiRefusal) -> Response {
        let ApiRefusal {
            status,
            code,
            message,
            rate,
            challenge,
        } = refusal;
        let mut answer = self.error(*status, code, message, rate.as_ref());
        let challenge = challenge.clone().unwrap_or_default();
        let challenge = match *status {
            StatusCode::UNAUTHORIZED => AuthChallenge {
                scope: None,
                ..challenge
            },
            StatusCode::FORBIDDEN if *code == "insufficient_scope" => AuthChallenge {
                error: Some(ChallengeError::InsufficientScope),
                ..challenge
            },
            _ => return answer,
        };
        let challenge = written(bearer_challenge(&self.iss, &challenge));
        answer
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, challenge);
        answer
    }
}

/// `tightestRate` of two limiters that both have to agree: the one with fewer calls left, then the one that starts anew sooner. The caller
/// must not read a budget it does not have.
#[must_use]
pub fn tightest(a: RateLimit, b: RateLimit) -> RateLimit {
    if (b.remaining, b.reset_sec) < (a.remaining, a.reset_sec) {
        b
    } else {
        a
    }
}

/// What a route of the partner API works with; a handler takes it as an argument.
#[derive(Clone, Debug)]
pub struct PartnerApi {
    pub grants: Grants,
    pub reply: PartnerReply,
}

impl PartnerApi {
    pub fn new(cx: &Cx) -> Result<Self, String> {
        let oauth = OAuth::from_config(&cx.config)?;
        Ok(Self {
            reply: PartnerReply {
                iss: oauth.issuer().into(),
            },
            grants: Grants {
                db: cx.db.clone(),
                fetch: cx.fetch.clone(),
                oauth: Arc::new(oauth),
            },
        })
    }
}

impl FromRequestParts<Cx> for PartnerApi {
    type Rejection = Response;

    async fn from_request_parts(_: &mut Parts, cx: &Cx) -> Result<Self, Response> {
        Self::new(cx).map_err(|error| {
            tracing::error!(error, "no partner API with these settings");
            bare_500()
        })
    }
}

/// None of these routes uses `route()`: an error nobody expected is Next's empty 500. `op` names it in the log.
pub fn or_500(answer: Result<Response, impl Display>, op: &'static str) -> Response {
    answer.unwrap_or_else(|error| {
        tracing::error!(%error, op, "a call to the partner API failed");
        bare_500()
    })
}

#[cfg(test)]
#[path = "respond_tests.rs"]
mod tests;
