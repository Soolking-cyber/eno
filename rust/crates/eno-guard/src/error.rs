//! The answers of the shared `route()` wrapper (`src/lib/api/handler.ts`).

use std::error::Error;

use axum::{
    body::Bytes,
    extract::{FromRequest, Request},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use http_body_util::{BodyExt, LengthLimitError, Limited};
use serde::Serialize;
use serde_json::{Value, json};

use crate::Secret;

include!(concat!(env!("OUT_DIR"), "/errors.rs"));

/// A code of `src/lib/api/errors.ts`. Made with [`code!`](crate::code), which does not compile for any other text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ErrorCode(&'static str);

impl ErrorCode {
    /// For [`code!`](crate::code) only: there the check runs in the compiler.
    #[doc(hidden)]
    #[must_use]
    pub const fn known(code: &'static str) -> Self {
        let mut i = 0;
        while i < CODES.len() && !same(CODES[i].as_bytes(), code.as_bytes()) {
            i += 1;
        }
        assert!(i < CODES.len(), "not a code of src/lib/api/errors.ts");
        Self(code)
    }
}

const fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// `code!("not_found")`: an [`ErrorCode`], checked while compiling.
///
/// ```compile_fail
/// eno_guard::code!("no_such_code");
/// ```
#[macro_export]
macro_rules! code {
    ($code:literal) => {
        const { $crate::ErrorCode::known($code) }
    };
}

/// `NextResponse.json(value)`: written by [`js_compat::json::stringify`], with the content type as Next spells it. `(status, Json(value))`
/// for another status.
pub struct Json<T>(pub T);

impl<T: Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Response {
        match js_compat::json::stringify(&self.0) {
            Ok(body) => {
                let kind = HeaderValue::from_static(JSON_CONTENT_TYPE);
                ([(header::CONTENT_TYPE, kind)], body).into_response()
            }
            Err(error) => {
                tracing::error!(%error, "an answer could not be written as JSON");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: ErrorCode,
    retry_after: Option<i32>,
}

impl ApiError {
    #[must_use]
    pub const fn new(code: ErrorCode, status: StatusCode) -> Self {
        Self {
            status,
            code,
            retry_after: None,
        }
    }
    #[must_use]
    pub const fn auth_required() -> Self {
        Self::new(code!("auth_required"), StatusCode::UNAUTHORIZED)
    }
    #[must_use]
    pub const fn not_admin() -> Self {
        Self::new(code!("Forbidden"), StatusCode::FORBIDDEN)
    }
    #[must_use]
    pub const fn not_cron() -> Self {
        Self::new(code!("forbidden"), StatusCode::UNAUTHORIZED)
    }
    #[must_use]
    pub const fn bad_request() -> Self {
        Self::new(code!("bad_request"), StatusCode::BAD_REQUEST)
    }
    #[must_use]
    pub const fn too_large() -> Self {
        Self::new(code!("payload_too_large"), StatusCode::PAYLOAD_TOO_LARGE)
    }
    /// The cause belongs in the log, never in the answer.
    #[must_use]
    pub const fn internal() -> Self {
        Self::new(code!("internal_error"), StatusCode::INTERNAL_SERVER_ERROR)
    }
    #[must_use]
    pub const fn rate_limited(retry_after_sec: i32) -> Self {
        Self {
            status: StatusCode::TOO_MANY_REQUESTS,
            code: code!("rate_limited"),
            retry_after: Some(retry_after_sec),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let code = self.code.0;
        match self.retry_after {
            None => (self.status, Json(json!({ "error": code }))).into_response(),
            Some(seconds) => (
                self.status,
                [(header::RETRY_AFTER, HeaderValue::from(seconds))],
                Json(json!({ "error": code, "retryAfterSeconds": seconds })),
            )
                .into_response(),
        }
    }
}

/// `NextResponse.json({ error: text }, { status })` for a text that is not one of the shared codes. A client may compare it, so it is copied
/// from the TypeScript route letter by letter.
pub fn error_text(status: StatusCode, text: impl Into<String>) -> Response {
    (status, Json(json!({ "error": text.into() }))).into_response()
}

/// Why a body gave no JSON. A route that takes a default for a body it cannot read may do so for [`BodyFault::Broken`] only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyFault {
    TooLarge,
    /// The visitor's connection ended before the body did.
    CutOff,
    Broken,
    /// JavaScript would have read it: a number beyond a double, or more than 128 levels.
    OnlyJavaScript,
}

impl BodyFault {
    /// What `route()` answers: 413 for too much, `bad` with 400 for the rest.
    #[must_use]
    pub const fn or(self, bad: ErrorCode) -> ApiError {
        match self {
            Self::TooLarge => ApiError::too_large(),
            _ => ApiError::new(bad, StatusCode::BAD_REQUEST),
        }
    }
}

/// The body of a request, of at most `most` bytes, and never more than the guard lets through ([`JSON_BODY_CAP`] for most routes). A length
/// named above it is refused unread.
pub async fn read_bytes(request: Request, most: usize) -> Result<Bytes, BodyFault> {
    let named = request.headers().get(header::CONTENT_LENGTH);
    let named = named.and_then(|length| length.to_str().ok()?.parse::<u64>().ok());
    if named.is_some_and(|length| usize::try_from(length).map_or(true, |length| length > most)) {
        return Err(BodyFault::TooLarge);
    }
    let body = Limited::new(request.into_body(), most);
    match body.collect().await {
        Ok(body) => Ok(body.to_bytes()),
        Err(error) if is_too_long(&*error) => Err(BodyFault::TooLarge),
        Err(_) => Err(BodyFault::CutOff),
    }
}

/// This reader's own limit, or the one the guard has put around every body.
fn is_too_long(error: &(dyn Error + 'static)) -> bool {
    error.is::<LengthLimitError>() || error.source().is_some_and(is_too_long)
}

/// [`read_bytes`] and then `JSON.parse`, by the one reader for all of the service, [`js_compat::json::parse_bytes`].
pub async fn read_json_within(request: Request, most: usize) -> Result<Value, BodyFault> {
    let bytes = read_bytes(request, most).await?;
    js_compat::json::parse_bytes(&bytes).map_err(|error| {
        if js_compat::json::only_javascript_reads(&error) {
            BodyFault::OnlyJavaScript
        } else {
            BodyFault::Broken
        }
    })
}

/// The JSON body of a request, of at most [`JSON_BODY_CAP`] bytes or of what the guard lets through for this route.
pub async fn read_json(request: Request) -> Result<Value, ApiError> {
    let bytes = Bytes::from_request(request, &())
        .await
        .map_err(|rejection| {
            if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
                ApiError::too_large()
            } else {
                ApiError::bad_request()
            }
        })?;
    js_compat::json::parse_bytes(&bytes).map_err(|_| ApiError::bad_request())
}

/// `Authorization: Bearer <CRON_SECRET>`. An unset secret refuses everyone.
#[must_use]
pub fn cron_allowed(secret: Option<&Secret>, headers: &HeaderMap) -> bool {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.as_bytes().strip_prefix(b"Bearer "));
    matches!((secret, token), (Some(secret), Some(token)) if secret.is(token))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::body::{Body, to_bytes};

    use super::*;

    async fn read(body: impl Into<Body>, most: usize) -> Result<Value, BodyFault> {
        read_json_within(Request::new(body.into()), most).await
    }

    #[tokio::test]
    async fn a_body_that_cannot_be_read_says_why() {
        assert_eq!(read("\u{feff}[1]", 6).await, Ok(json!([1])));
        assert_eq!(read(r#""\ud83d""#, 99).await, Ok(json!("\u{fffd}")));
        assert_eq!(read("[12345]", 6).await, Err(BodyFault::TooLarge));
        assert_eq!(read("", 6).await, Err(BodyFault::Broken));
        assert_eq!(read("{", 6).await, Err(BodyFault::Broken));
        assert_eq!(read("1e999", 6).await, Err(BodyFault::OnlyJavaScript));
        let deep = "[".repeat(200) + &"]".repeat(200);
        assert_eq!(read(deep, 999).await, Err(BodyFault::OnlyJavaScript));
        let named = Request::builder().header("content-length", "7");
        let named = named.body(Body::from("[1]")).unwrap();
        assert_eq!(read_bytes(named, 6).await, Err(BodyFault::TooLarge));
        assert_eq!(read("[1,2,3,4]", 8).await, Err(BodyFault::TooLarge));
    }

    #[tokio::test]
    async fn an_answer_is_written_as_javascript_writes_it() {
        let answer = error_text(StatusCode::CONFLICT, "Already \"there\"");
        assert_eq!(answer.status(), StatusCode::CONFLICT);
        let body = to_bytes(answer.into_body(), 99).await.unwrap();
        assert_eq!(body, r#"{"error":"Already \"there\""}"#);
        let price = Json(json!({ "price": 12_000_000.0 })).into_response();
        let body = to_bytes(price.into_body(), 99).await.unwrap();
        assert_eq!(body, r#"{"price":12000000}"#);
    }
}
