//! `src/lib/api/idempotency.ts`; unit `area:v1#2`, note `area-v1-2.md`.

use axum::http::HeaderMap;
use axum::response::Response;
use eno_db::Db;
use eno_guard::Limit;
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Outcome {
    pub status: u16,
    pub body: Value,
}

pub async fn with_idempotency<F, E>(
    db: &Db,
    headers: &HeaderMap,
    key_id: &str,
    rate: &Limit,
    run: F,
) -> Result<Response, E>
where
    F: Future<Output = Result<Outcome, E>>,
{
    todo!()
}
