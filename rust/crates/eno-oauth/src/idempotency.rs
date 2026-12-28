//! `src/lib/api/idempotency.ts`; unit `area:v1#2`, note `area-v1-2.md`.
//!
//! A partner repeats a call it got no answer to, with the same `Idempotency-Key`, and it must not happen twice: the work runs once for each
//! API key and `Idempotency-Key`, and for a day the repeat gets the first answer.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::{
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use eno_db::{Db, DbError, RateLimit};
use eno_guard::Json;
use js_compat::text::{trim, utf16_truncate};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::respond::mark;

const KEPT: Duration = Duration::from_secs(86_400);
/// How long a run may take before a repeat starts it again.
const CLAIMED: Duration = Duration::from_secs(120);
const LONGEST_KEY: usize = 200;

/// What the work answers. Only a success is kept: after anything else the partner may try again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    pub status: u16,
    pub body: Value,
}

/// `withIdempotency`. `key_id` is the caller's [`crate::auth::ApiAuth::key_id`]. Without the header the work just runs.
///
/// It goes on to its end when the partner hangs up: that is the call it will repeat. A store that does not answer never stops the work.
pub async fn with_idempotency<F, E>(
    db: &Db,
    headers: &HeaderMap,
    key_id: &str,
    rate: &RateLimit,
    run: F,
) -> Result<Response, E>
where
    F: Future<Output = Result<Outcome, E>> + Send + 'static,
    E: From<DbError> + Send + 'static,
{
    let Some(key) = asked_key(headers) else {
        return Ok(answer(db.run_to_end(run).await?, rate, false));
    };
    let once = Once {
        db: db.clone(),
        answer: format!("idem:{key_id}:{key}"),
    };
    let (outcome, replayed) = db.run_to_end(once.run(run)).await?;
    Ok(answer(outcome, rate, replayed))
}

/// Read as Latin-1, as Node reads a header.
fn asked_key(headers: &HeaderMap) -> Option<String> {
    let key = headers.get("idempotency-key")?.as_bytes();
    let key: String = key.iter().copied().map(char::from).collect();
    let key = utf16_truncate(trim(&key), LONGEST_KEY);
    (!key.is_empty()).then_some(key)
}

/// Without the `Link` of the other answers, as in TypeScript.
fn answer(outcome: Outcome, rate: &RateLimit, replayed: bool) -> Response {
    let status = StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut answer = (status, Json(outcome.body)).into_response();
    mark(answer.headers_mut(), Some(rate));
    if replayed {
        const REPLAYED: HeaderName = HeaderName::from_static("idempotency-replayed");
        let yes = HeaderValue::from_static("true");
        answer.headers_mut().insert(REPLAYED, yes);
    }
    answer
}

struct Once {
    db: Db,
    /// The key of the kept answer.
    answer: String,
}

impl Once {
    /// The answer, and whether it is an old one.
    async fn run<E>(
        self,
        run: impl Future<Output = Result<Outcome, E>> + Send,
    ) -> Result<(Outcome, bool), E> {
        if let Some(kept) = self.kept().await {
            return Ok(kept);
        }
        let kv = self.db.kv();
        // Without this claim, a partner that gave up waiting and asks again would run it a second time beside the first.
        let claim = format!("{}:running", self.answer);
        let won = kv.set_if_absent(&claim, &"1", Some(CLAIMED)).await;
        if !won.unwrap_or(true) {
            return Ok(self.kept().await.unwrap_or_else(in_progress));
        }
        let outcome = run.await;
        if let Ok(outcome) = &outcome
            && (200..300).contains(&outcome.status)
            && let Err(error) = kv.set(&self.answer, outcome, Some(KEPT)).await
        {
            tracing::error!(%error, op = "idempotency.set", "a repeat of this call will run again");
        }
        if let Err(error) = kv.delete(&claim).await {
            tracing::error!(%error, op = "idempotency.del", "a repeat of this call has to wait");
        }
        outcome.map(|outcome| (outcome, false))
    }

    async fn kept(&self) -> Option<(Outcome, bool)> {
        let kept = self.db.kv().get::<Value>(&self.answer).await.ok()??;
        // A partner's key can end in `:running` and so meet the claim of another call, which is still at work.
        let kept = serde_json::from_value(kept).map(|kept| (kept, true));
        Some(kept.unwrap_or_else(|_| in_progress()))
    }
}

fn in_progress() -> (Outcome, bool) {
    let message = "A request with this Idempotency-Key is still processing. Retry shortly.";
    let body = json!({ "error": { "code": "idempotency_in_progress", "message": message } });
    (Outcome { status: 409, body }, false)
}

#[cfg(test)]
#[path = "idempotency_tests.rs"]
mod tests;
