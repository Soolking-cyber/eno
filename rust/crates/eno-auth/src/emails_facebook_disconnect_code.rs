//! `src/lib/emails/facebook-disconnect-code.ts`; unit `area:auth#2`, note `area-auth-2.md`.

use axum::http::HeaderMap;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct BadSignature {}

pub fn verify_standard_webhook(
    secret: &str,
    headers: &HeaderMap,
    body: &[u8],
    now: i64,
) -> Result<Value, BadSignature> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct FailureRecord {
    pub n: i64,
    pub until: i64,
    pub started_at: Option<i64>,
}
