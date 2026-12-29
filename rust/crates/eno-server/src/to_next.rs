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
use http_body_util::BodyExt;

const ACCEL: HeaderName = HeaderName::from_static("x-accel-redirect");
const TO_NEXT: HeaderValue = HeaderValue::from_static("@eno_rs_to_next");

pub(crate) fn to_next() -> Response {
    ([(ACCEL, TO_NEXT)], Body::empty()).into_response()
}

/// `/api/v1`: an API key, and nobody, are answered here. An access token is signed with a key that this service does not have.
pub(crate) async fn all_but_keys(request: Request, next: Next) -> Response {
    let headers = request.headers();
    if headers.contains_key(header::AUTHORIZATION) && !carries_api_key(headers) {
        return hand_over(request).await;
    }
    next.run(request).await
}

/// [`to_next`] for a request whose body nobody has read. It is read to its end, piece by piece: nginx may miss an answer that comes while it is
/// still sending.
pub(crate) async fn hand_over(request: Request) -> Response {
    let mut body = request.into_body();
    while let Some(piece) = body.frame().await {
        if let Err(error) = piece {
            tracing::warn!(%error, "a request to the partner API ended early");
            return eno_guard::bare_500();
        }
    }
    to_next()
}

#[cfg(test)]
#[path = "to_next_tests.rs"]
mod tests;
