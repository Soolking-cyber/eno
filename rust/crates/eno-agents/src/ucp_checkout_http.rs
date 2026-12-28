//! `src/lib/ucp/checkout-http.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.

use eno_db::Db;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct CheckoutError {}

pub fn checkout_error(code: &str, content: &str, severity: Severity, path: Option<&str>) -> Value {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Recoverable,
    Unrecoverable,
}

#[derive(Clone, Debug)]
pub struct Limited {
    pub reset_sec: i32,
}

pub async fn checkout_limited(db: &Db, ip: &str) -> Option<Limited> {
    todo!()
}

pub async fn create_limited(db: &Db, ip: &str, profile: &str) -> Option<Limited> {
    todo!()
}
