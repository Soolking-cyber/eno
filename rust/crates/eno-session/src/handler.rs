//! `src/lib/api/handler.ts`: `route()`, which a handler here writes out itself. In this order, because each step costs more than the last
//! and a refused caller must not reach the next one:
//!
//! 1. The caller. `userId` and `profile`: 401 [`ApiError::auth_required`]. `admin`: 403 [`ApiError::not_admin`]. `cron`:
//!    [`eno_guard::cron_allowed`], else 401 [`ApiError::not_cron`]. An agent (`eno_oauth::agent_auth::Caller::Agent`) only where the
//!    TypeScript route says `agent: true`.
//! 2. The limit, by [`eno_guard::enforce`]: keyed by the caller, by the address where there is none (`admin` and `cron` too). An agent has a
//!    budget of its own, and a strict one.
//! 3. The body: [`eno_guard::read_json_within`] and `BodyFault::or` with the route's own code, which a body of the wrong shape gets too.
//! 4. The work. An error nobody expected is logged and answered as [`ApiError::internal`].
#![warn(unused, clippy::all)]

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_guard::{ApiError, ErrorCode};

/// `{ "error": code }`
pub fn api_fail(code: ErrorCode, status: StatusCode) -> Response {
    ApiError::new(code, status).into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::body::to_bytes;
    use eno_guard::code;

    use super::*;

    #[tokio::test]
    async fn a_refusal_reads_as_in_typescript() {
        let answer = api_fail(code!("account_changed"), StatusCode::CONFLICT);
        assert_eq!(answer.status(), 409);
        let body = to_bytes(answer.into_body(), 100).await.unwrap();
        assert_eq!(body, r#"{"error":"account_changed"}"#);
    }
}
