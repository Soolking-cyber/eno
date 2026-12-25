use std::{collections::HashMap, time::Duration};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use eno_guard::{Limit, RateLimiter, Verdict};

use crate::{Db, DbError, read::Bounds};

/// The length of a limit's window, written as in TypeScript: `'10 m'` is `Window::minutes(10)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window(i32);

impl Window {
    #[must_use]
    pub const fn seconds(n: i32) -> Self {
        Self(n)
    }
    #[must_use]
    pub const fn minutes(n: i32) -> Self {
        Self(n * 60)
    }
    #[must_use]
    pub const fn hours(n: i32) -> Self {
        Self(n * 3600)
    }
    #[must_use]
    pub const fn days(n: i32) -> Self {
        Self(n * 86_400)
    }
}

/// The twin of `RateLimitResult` in `src/lib/ratelimit.ts`, where the header semantics are explained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateLimit {
    pub success: bool,
    pub limit: i32,
    pub remaining: i32,
    pub reset_sec: i32,
    pub window_sec: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cooldown {
    pub allowed: bool,
    pub retry_after_sec: i32,
}

impl Db {
    /// Counts one attempt in the same rows as the TypeScript limiter: same `name`, same `key`, one shared budget.
    ///
    /// If the database fails, a plain limit lets the request pass.
    pub async fn rate_limit(&self, name: &str, key: &str, limit: i32, window: Window) -> RateLimit {
        self.count(name, key, limit, window, true).await
    }

    /// For routes that cost money or show personal data: if the database fails, the request is refused.
    pub async fn rate_limit_strict(
        &self,
        name: &str,
        key: &str,
        limit: i32,
        window: Window,
    ) -> RateLimit {
        self.count(name, key, limit, window, false).await
    }

    async fn count(
        &self,
        name: &str,
        key: &str,
        limit: i32,
        Window(window_sec): Window,
        pass_on_failure: bool,
    ) -> RateLimit {
        // `now()` is one value for the whole statement, so the reset belongs to the slot just counted.
        let row = sqlx::query!(
                r#"SELECT r.success AS "success!", r.remaining AS "remaining!",
                      greatest(1, ceil($4::int - mod(extract(epoch FROM now())::numeric, $4::int)))::int AS "reset_sec!"
                 FROM rl_check($1, $2, $3::int, $4::int) r"#,
                name,
                key,
                limit,
                window_sec
            ).fetch_one(self.within(Bounds::CALL)).await;
        match row {
            Ok(row) => RateLimit {
                success: row.success,
                limit,
                remaining: row.remaining,
                reset_sec: row.reset_sec,
                window_sec,
            },
            Err(error) => {
                tracing::error!(name, error = %error, "rate limit failed");
                RateLimit {
                    success: pass_on_failure,
                    limit,
                    remaining: 0,
                    reset_sec: window_sec,
                    window_sec,
                }
            }
        }
    }

    /// One winner per step, each wait longer than the last. Refuses when the database fails.
    pub async fn escalating_cooldown(&self, name: &str, key: &str, steps: &[i32]) -> Cooldown {
        let steps: Vec<i32> = steps.iter().map(|step| (*step).max(1)).collect();
        let row = sqlx::query!(
            r#"SELECT allowed AS "allowed!", retry_after_sec AS "retry_after_sec!"
                 FROM rl_cooldown_claim($1, $2, $3::int[])"#,
            name,
            key,
            &steps
        )
        .fetch_one(self.within(Bounds::CALL))
        .await;
        match row {
            Ok(row) => Cooldown {
                allowed: row.allowed,
                retry_after_sec: row.retry_after_sec,
            },
            Err(error) => {
                tracing::error!(name, error = %error, "cooldown failed");
                Cooldown {
                    allowed: false,
                    retry_after_sec: steps.first().copied().unwrap_or(60),
                }
            }
        }
    }

    #[must_use]
    pub fn kv(&self) -> Kv<'_> {
        Kv(self)
    }
}

/// The guard's door to the same counters.
impl RateLimiter for Db {
    async fn check(&self, limit: &Limit, key: &str) -> Verdict {
        let window = Window::seconds(limit.window_sec);
        let counted = self
            .count(limit.bucket, key, limit.max, window, !limit.strict)
            .await;
        Verdict {
            allowed: counted.success,
            reset_sec: counted.reset_sec,
        }
    }
}

/// The key-value store both apps share (`kv` in `src/lib/ratelimit.ts`). Every call returns its error: the caller
/// decides whether a failure lets the work pass. After a `Connection` error a write may still have been saved.
pub struct Kv<'a>(&'a Db);

impl Kv<'_> {
    /// `None` when the key is absent, expired or holds JSON `null`.
    pub async fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, DbError> {
        let value = sqlx::query_scalar!("SELECT kv_get($1)", key)
            .fetch_one(self.0.within(Bounds::CALL))
            .await?;
        value.map(read).transpose().map(Option::flatten)
    }

    pub async fn set(
        &self,
        key: &str,
        value: &impl Serialize,
        ttl: Option<Duration>,
    ) -> Result<(), DbError> {
        self.write(key, value, ttl, false).await.map(|_| ())
    }

    /// `false` when a live value is already there.
    pub async fn set_if_absent(
        &self,
        key: &str,
        value: &impl Serialize,
        ttl: Option<Duration>,
    ) -> Result<bool, DbError> {
        self.write(key, value, ttl, true).await
    }

    async fn write(
        &self,
        key: &str,
        value: &impl Serialize,
        ttl: Option<Duration>,
        if_absent: bool,
    ) -> Result<bool, DbError> {
        let value = json(value)?;
        Ok(sqlx::query_scalar!(
            r#"SELECT kv_set($1, $2::jsonb, $3::int, $4) AS "won!""#,
            key,
            value,
            ttl.map(seconds),
            if_absent
        )
        .fetch_one(self.0.within(Bounds::CALL))
        .await?)
    }

    /// With a `ttl`, every call restarts it.
    pub async fn incr_by(&self, key: &str, by: i64, ttl: Option<Duration>) -> Result<i64, DbError> {
        Ok(sqlx::query_scalar!(
            r#"SELECT kv_incrby($1, $2, $3::int) AS "value!""#,
            key,
            by,
            ttl.map(seconds)
        )
        .fetch_one(self.0.within(Bounds::CALL))
        .await?)
    }

    pub async fn delete(&self, key: &str) -> Result<(), DbError> {
        sqlx::query!("SELECT kv_del($1)", key)
            .execute(self.0.within(Bounds::CALL))
            .await?;
        Ok(())
    }

    /// One round trip for many keys. A missing key is absent from the map.
    pub async fn get_many<T: DeserializeOwned>(
        &self,
        keys: &[String],
    ) -> Result<HashMap<String, T>, DbError> {
        let rows = sqlx::query!(
            r#"SELECT k AS "k!", kv_get(k) AS v FROM unnest($1::text[]) AS k"#,
            keys
        )
        .fetch_all(self.0.within(Bounds::CALL))
        .await?;
        let mut found = HashMap::with_capacity(rows.len());
        for row in rows {
            if let Some(value) = row.v.map(read).transpose()?.flatten() {
                found.insert(row.k, value);
            }
        }
        Ok(found)
    }

    pub async fn set_many(
        &self,
        entries: &[(String, Value)],
        ttl: Duration,
    ) -> Result<(), DbError> {
        // One order for everybody: two calls that write the same keys in opposite orders would deadlock.
        let mut entries: Vec<&(String, Value)> = entries.iter().collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let keys: Vec<String> = entries.iter().map(|(key, _)| key.clone()).collect();
        let values = entries
            .iter()
            .map(|(_, value)| json(value))
            .collect::<Result<Vec<_>, _>>()?;
        sqlx::query!(
            r#"SELECT kv_set(t.k, t.v, $3::int, false)
                 FROM unnest($1::text[], $2::jsonb[]) AS t(k, v)"#,
            &keys,
            &values,
            seconds(ttl)
        )
        .fetch_all(self.0.within(Bounds::BATCH))
        .await?;
        Ok(())
    }
}

/// Rounded up: a lifetime of zero seconds has already ended.
fn seconds(ttl: Duration) -> i32 {
    i32::try_from(ttl.as_millis().div_ceil(1000))
        .unwrap_or(i32::MAX)
        .max(1)
}

fn read<T: DeserializeOwned>(value: Value) -> Result<Option<T>, DbError> {
    if value.is_null() {
        return Ok(None);
    }
    serde_json::from_value(value).map(Some).map_err(bad_json)
}

fn json(value: &impl Serialize) -> Result<Value, DbError> {
    let mut value = serde_json::to_value(value).map_err(bad_json)?;
    whole_floats_to_integers(&mut value);
    Ok(value)
}

fn bad_json(error: serde_json::Error) -> DbError {
    sqlx::Error::Decode(Box::new(error)).into()
}

/// JavaScript writes `1` where Rust writes `1.0`, and `kv_incrby` cannot read `1.0` back as a number.
fn whole_floats_to_integers(value: &mut Value) {
    match value {
        Value::Number(number) if number.is_f64() => {
            // 2^53: beyond it neighbouring integers are no longer distinct in JavaScript either.
            if let Some(float) = number.as_f64()
                && float.fract() == 0.0
                && float.abs() <= 9_007_199_254_740_992.0
                && let Ok(whole) = format!("{float:.0}").parse::<i64>()
            {
                *value = whole.into();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(whole_floats_to_integers),
        Value::Object(map) => map.values_mut().for_each(whole_floats_to_integers),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json as value;

    use super::*;

    #[test]
    fn windows_match_the_typescript_units() {
        assert_eq!(Window::minutes(10), Window::seconds(600));
        assert_eq!(Window::hours(24), Window::days(1));
    }

    #[test]
    fn a_short_lifetime_is_never_zero() {
        assert_eq!(seconds(Duration::from_millis(500)), 1);
        assert_eq!(seconds(Duration::from_millis(1001)), 2);
        assert_eq!(seconds(Duration::ZERO), 1);
        assert_eq!(seconds(Duration::MAX), i32::MAX);
    }

    #[test]
    fn whole_floats_are_stored_as_javascript_writes_them() {
        let stored = json(&value!({"a": 1.0, "b": [2.5, -0.0], "c": "1.0"})).ok();
        assert_eq!(
            stored.map(|v| v.to_string()).as_deref(),
            Some(r#"{"a":1,"b":[2.5,0],"c":"1.0"}"#)
        );
    }
}
