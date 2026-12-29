//! `src/lib/odp/http.ts`; unit `area:odp#1`, note `area-odp-1.md`.
//!
//! The door of the ODP routes: `Accept`, the limits by address and for everybody, and the two media types. The services edition's 404 is
//! not ported (DECISIONS 1).
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

use axum::{
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::log::{ErrorInfo, log_error};
use eno_db::{Db, RateLimit, Window};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::odp_service::{InvalidParam, ODP_MEDIA, OdpFail, problem};

const PER_IP_PER_MIN: i32 = 120;
const GLOBAL_PER_MIN: i32 = 2400;
const PROBLEM_MEDIA: &str = "application/problem+json";

/// `rateLimit(name, key, limit, '1 m')`.
pub trait Limits: Sync {
    fn count(&self, name: &str, key: &str, limit: i32) -> impl Future<Output = RateLimit> + Send;
}

impl Limits for Db {
    async fn count(&self, name: &str, key: &str, limit: i32) -> RateLimit {
        self.rate_limit(name, key, limit, Window::minutes(1)).await
    }
}

fn cors() -> [(HeaderName, HeaderValue); 3] {
    [
        (
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        ),
        (
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, OPTIONS"),
        ),
        (
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("Accept, Accept-Language, If-None-Match"),
        ),
    ]
}

/// `odpOptions`.
#[must_use]
pub fn odp_options() -> Response {
    (StatusCode::NO_CONTENT, cors()).into_response()
}

/// No `Accept`, an empty one, or one that names the media type, JSON or a wildcard anywhere in it. No q-values.
fn accepts(headers: &HeaderMap) -> bool {
    // Several lines are one value in JavaScript.
    let lines: Vec<String> = headers
        .get_all(header::ACCEPT)
        .iter()
        // As the server and `Headers` hand it over: without the blanks around it.
        .map(|line| {
            String::from_utf8_lossy(line.as_bytes())
                .trim_matches([' ', '\t'])
                .to_owned()
        })
        .collect();
    let accept = lines.join(", ").to_ascii_lowercase();
    accept.is_empty()
        || [
            "application/odp+json",
            "application/json",
            "application/*",
            "*/*",
        ]
        .iter()
        .any(|wanted| accept.contains(wanted))
}

fn answer(status: StatusCode, media: &'static str, cache: &str, body: String) -> Response {
    let mut response = (status, cors(), body).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(media));
    if let Ok(cache) = HeaderValue::from_str(cache) {
        headers.insert(header::CACHE_CONTROL, cache);
    }
    response
}

/// An error as Problem Details, never cached.
fn fail(status: StatusCode, code: &str, title: &str, invalid: Option<&InvalidParam>) -> Response {
    let body = problem(status.as_u16(), code, title, invalid);
    let body = js_compat::json::stringify(&body).unwrap_or_default();
    answer(status, PROBLEM_MEDIA, "no-store", body)
}

/// What the log line of a failure carries beside the error.
pub(crate) fn log_context() -> Map<String, Value> {
    Map::from_iter([("op".to_owned(), Value::from("odp.get"))])
}

fn internal(error: &dyn std::fmt::Display) -> Response {
    log_error(
        ErrorInfo {
            name: Some("Error".to_owned()),
            message: error.to_string(),
            stack: None,
        },
        log_context(),
    );
    fail(
        StatusCode::INTERNAL_SERVER_ERROR,
        "INTERNAL_ERROR",
        "Something went wrong on our side; retry.",
        None,
    )
}

/// `odpGet`. `run` is not polled unless the request passes the door; `None` from it is a 404.
pub async fn odp_get<T: Serialize>(
    limits: &impl Limits,
    ip: &str,
    headers: &HeaderMap,
    max_age: u32,
    run: impl Future<Output = Result<Option<T>, OdpFail>>,
) -> Response {
    if !accepts(headers) {
        let title = format!("This Service answers in {ODP_MEDIA}.");
        return fail(StatusCode::NOT_ACCEPTABLE, "NOT_ACCEPTABLE", &title, None);
    }
    // Both count, also when one refuses.
    let (one, all) = tokio::join!(
        limits.count("odp-ip", ip, PER_IP_PER_MIN),
        limits.count("odp-global", "all", GLOBAL_PER_MIN)
    );
    if !one.success || !all.success {
        let reset = if one.success { all } else { one }.reset_sec;
        let mut response = fail(
            StatusCode::TOO_MANY_REQUESTS,
            "RATE_LIMITED",
            "Too many requests; retry shortly.",
            None,
        );
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from(reset));
        return response;
    }
    let body = match run.await {
        Ok(Some(body)) => body,
        Ok(None) => {
            return fail(
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
                "No such Offering.",
                None,
            );
        }
        Err(OdpFail::Problem {
            status,
            code,
            title,
            invalid,
        }) => return fail(status, code, &title, invalid.as_ref()),
        Err(OdpFail::Internal(error)) => return internal(&error),
    };
    let body = match js_compat::json::stringify(&body) {
        Ok(body) => body,
        Err(error) => return internal(&error),
    };
    let cache = format!("public, max-age={max_age}");
    let mut response = answer(StatusCode::OK, ODP_MEDIA, &cache, body);
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_LANGUAGE, HeaderValue::from_static("en"));
    // A cache must not hand a 406 or this body to a request that negotiated differently.
    headers.insert(header::VARY, HeaderValue::from_static("Accept"));
    response
}
