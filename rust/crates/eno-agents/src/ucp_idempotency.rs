//! `src/lib/ucp/idempotency.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.

use crate::ucp_checkout::CheckoutFailure;
use eno_db::Db;
use eno_fetch::Reply;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Outcome {
    pub status: u16,
    pub body: Value,
    pub keep: bool,
}

pub fn outcome(result: Result<Option<Reply>, CheckoutFailure>) -> Outcome {
    todo!()
}

#[derive(Clone, Debug)]
pub struct Replied {
    pub outcome: Outcome,
    pub replayed: bool,
}

pub async fn idempotent<F>(db: &Db, scope: &str, key: &str, raw: &str, run: F) -> Replied
where
    F: Future<Output = Outcome>,
{
    todo!()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stored {
    pub status: u16,
    pub body: Value,
    pub h: String,
}
