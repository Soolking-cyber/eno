//! What a route asks of the rate limiter. `eno-db` implements it over the same SQL functions as TypeScript.

use std::future::Future;

use crate::ApiError;

/// One limit of `rust/contract/rate-limits.json`. The two servers share a budget only if `bucket` and the key are byte-equal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    pub bucket: &'static str,
    pub max: i32,
    pub window_sec: i32,
    /// Refuse when the limiter itself fails. Without it such a request passes.
    pub strict: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub allowed: bool,
    /// Seconds until the window moves on, at least 1.
    pub reset_sec: i32,
}

pub trait RateLimiter: Send + Sync {
    /// Counts one attempt, a refused one too. Never fails: `limit.strict` says what a broken limiter answers.
    fn check(&self, limit: &Limit, key: &str) -> impl Future<Output = Verdict> + Send;
}

pub async fn enforce(limiter: &impl RateLimiter, limit: &Limit, key: &str) -> Result<(), ApiError> {
    let verdict = limiter.check(limit, key).await;
    if verdict.allowed {
        Ok(())
    } else {
        Err(ApiError::rate_limited(verdict.reset_sec))
    }
}
