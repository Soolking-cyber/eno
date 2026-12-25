//! The answers of the shared `route()` wrapper (`src/lib/api/handler.ts`).

use axum::{
    body::Bytes,
    extract::{FromRequest, Request},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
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

/// `axum::Json` with the content type spelled as Next spells it.
pub struct Json<T>(pub T);

impl<T: Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Response {
        match serde_json::to_vec(&self.0) {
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

/// The JSON body of a request, of at most [`JSON_BODY_CAP`] bytes unless the route's `DefaultBodyLimit` says otherwise.
///
/// Three bodies that `JSON.parse` takes are a 400 here: half a surrogate pair (`"\ud83d"`), a number beyond f64, and more than 128
/// levels. A route whose clients send cut-off text must settle the first one before it moves.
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
    // As TextDecoder reads it: a byte-order mark is dropped and a broken byte becomes U+FFFD.
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    serde_json::from_str(text).map_err(|_| ApiError::bad_request())
}

/// `Authorization: Bearer <CRON_SECRET>`. An unset secret refuses everyone.
#[must_use]
pub fn cron_allowed(secret: Option<&Secret>, headers: &HeaderMap) -> bool {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.as_bytes().strip_prefix(b"Bearer "));
    matches!((secret, token), (Some(secret), Some(token)) if secret.is(token))
}
