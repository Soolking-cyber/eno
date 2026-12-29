//! Handing a request on to Next: addresses that are Rust's for some callers and Next's for others.
//!
//! Nothing is asked of Next here. The answer names a location of nginx (`infra/vn-node/rs/eno-rs-location.conf`), which then sends the
//! request there as it came, with its body. ⛔ Decided before anything is counted or read from the database, or a caller would pay
//! twice; and the answer has nothing else in it, for nginx copies some headers of it into the answer of Next.

use axum::{
    body::Body,
    extract::Request,
    http::{HeaderName, HeaderValue, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use eno_oauth::auth::carries_api_key;

const ACCEL: HeaderName = HeaderName::from_static("x-accel-redirect");
const TO_NEXT: HeaderValue = HeaderValue::from_static("@eno_rs_to_next");

pub(crate) fn to_next() -> Response {
    ([(ACCEL, TO_NEXT)], Body::empty()).into_response()
}

pub(crate) fn is_to_next(answer: &Response) -> bool {
    answer.headers().contains_key(ACCEL)
}

/// The reads of `/api/v1`: an API key, and nobody, are answered here. An access token is signed with a key that this service does not have.
pub(crate) async fn all_but_keys(request: Request, next: Next) -> Response {
    let headers = request.headers();
    if headers.contains_key(header::AUTHORIZATION) && !carries_api_key(headers) {
        return to_next();
    }
    next.run(request).await
}

#[cfg(test)]
#[path = "to_next_tests.rs"]
mod tests;
