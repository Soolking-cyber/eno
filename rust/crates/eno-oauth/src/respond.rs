//! `src/lib/api/respond.ts`; unit `area:v1#2`, note `area-v1-2.md`.

use crate::auth::ApiRefusal;
use axum::http::HeaderName;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::response::Response;
use eno_guard::Limit;
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

pub fn rate_limit_headers(rate: &Limit) -> [(HeaderName, HeaderValue); 4] {
    todo!()
}

#[derive(Clone, Debug)]
pub struct PartnerReply {
    pub iss: Arc<str>,
}

impl PartnerReply {
    pub fn ok<T: Serialize>(&self, data: &T, rate: Option<&Limit>, status: StatusCode) -> Response {
        todo!()
    }
    pub fn error(
        &self,
        status: StatusCode,
        code: &str,
        message: &str,
        rate: Option<&Limit>,
    ) -> Response {
        todo!()
    }
    pub fn refused(&self, r: &ApiRefusal) -> Response {
        todo!()
    }
}

pub fn tightest(a: Limit, b: Limit) -> Limit {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub fn api_auth_error(r: &Value) -> Response {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub fn api_error(status: f64, code: &str, message: &str, rate: &Value) -> Response {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub fn api_ok(data: &Value, rate: &Value, status: f64) -> Response {
    todo!()
}
