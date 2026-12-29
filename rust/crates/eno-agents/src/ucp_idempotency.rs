//! `src/lib/ucp/idempotency.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.
//!
//! A repeat of a state-changing call with the same `Idempotency-Key` gets the stored answer for 48 hours; with another body it is refused.
//! Without its storage nothing runs. An answer of 500 or one that asks for a retry is not stored.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_db::{Db, DbError};
use js_compat::base64::encode_url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::ucp_checkout_http::{Severity, checkout_error, went_wrong};

const KEPT: Duration = Duration::from_secs(48 * 3600);
const RUNNING: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub status: u16,
    pub body: Value,
    /// False: an answer that says "retry", never stored.
    pub keep: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Replied {
    pub outcome: Outcome,
    pub replayed: bool,
}

/// ⚠️ A body read back has the key order of `jsonb`, as in TypeScript.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stored {
    pub status: u16,
    pub body: Value,
    pub h: String,
}

fn sha(text: &str) -> String {
    encode_url(&Sha256::digest(text))
}

/// `idemFail`.
fn fail(status: u16, code: &str, content: &str) -> Outcome {
    Outcome {
        status,
        body: checkout_error(code, content, Severity::Recoverable, None),
        keep: false,
    }
}

fn unavailable() -> Outcome {
    let content = "Idempotency storage is unavailable; retry shortly.";
    fail(503, "idempotency_unavailable", content)
}

/// Awaited to its end when the visitor leaves. A panic is a failure of ours.
pub(crate) async fn run_whole<F>(db: &Db, run: F) -> Outcome
where
    F: Future<Output = Outcome> + Send + 'static,
{
    let whole = async move { Ok::<_, DbError>(run.await) };
    db.run_to_end(whole).await.unwrap_or_else(|error| {
        tracing::error!(%error, "ucp.checkout");
        went_wrong()
    })
}

/// `scope`: whose and which operation; `raw`: what a repeat must have in common.
pub async fn idempotent<F>(db: &Db, scope: &str, key: &str, raw: &str, run: F) -> Replied
where
    F: Future<Output = Outcome> + Send + 'static,
{
    let k = format!("ucp:idem:{}:{}", sha(scope), sha(key));
    let h = sha(raw);
    let whole = {
        let db = db.clone();
        async move { Ok::<_, DbError>(once(&db, &k, h, run).await) }
    };
    db.run_to_end(whole).await.unwrap_or_else(|error| {
        tracing::error!(%error, "ucp.checkout");
        Replied {
            outcome: went_wrong(),
            replayed: false,
        }
    })
}

async fn once<F>(db: &Db, k: &str, h: String, run: F) -> Replied
where
    F: Future<Output = Outcome> + Send + 'static,
{
    let now = |outcome| Replied {
        outcome,
        replayed: false,
    };
    match db.kv().get::<Stored>(k).await {
        Ok(Some(stored)) if stored.h == h => {
            let Stored { status, body, .. } = stored;
            return Replied {
                outcome: Outcome {
                    status,
                    body,
                    keep: true,
                },
                replayed: true,
            };
        }
        Ok(Some(_)) => {
            let content = "This Idempotency-Key was used with a different request body.";
            return now(fail(409, "idempotency_key_reused", content));
        }
        Ok(None) => {}
        Err(error) => {
            tracing::error!(%error, "ucp.idem.get");
            return now(unavailable());
        }
    }
    let running = format!("{k}:run");
    match db.kv().set_if_absent(&running, &h, Some(RUNNING)).await {
        Ok(true) => {}
        Ok(false) => {
            let content = "A request with this Idempotency-Key is still running; retry shortly.";
            return now(fail(409, "idempotency_in_progress", content));
        }
        Err(error) => {
            tracing::error!(%error, "ucp.idem.claim");
            return now(unavailable());
        }
    }
    // A task of its own: after a panic the claim is still taken back.
    let out = run_whole(db, run).await;
    if out.status < 500 && out.keep {
        let stored = Stored {
            status: out.status,
            body: out.body.clone(),
            h,
        };
        if let Err(error) = db.kv().set(k, &stored, Some(KEPT)).await {
            // It ran, but its key is not kept: a retry runs it again.
            tracing::error!(%error, "ucp.idem.set");
        }
    }
    if let Err(error) = db.kv().delete(&running).await {
        tracing::error!(%error, "ucp.idem.del");
    }
    now(out)
}

#[cfg(test)]
#[path = "ucp_idempotency_tests.rs"]
mod tests;
