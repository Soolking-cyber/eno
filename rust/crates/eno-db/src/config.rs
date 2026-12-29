use std::{fmt, net::IpAddr, str::FromStr, time::Duration};

use sqlx::postgres::PgConnectOptions;

/// Two apps share 100 connections with Supabase's own services, and a deploy adds the build's workers.
pub const MAX_POOL: usize = 12;

/// The same bound the TypeScript server sets (`src/lib/db-pool-config.ts`).
pub(crate) const STATEMENT_TIMEOUT: Duration = Duration::from_secs(30);
const IDLE_IN_TRANSACTION: Duration = Duration::from_secs(10);
/// Waiting for a row or an advisory lock.
pub(crate) const LOCK_TIMEOUT: Duration = Duration::from_secs(10);

/// A quiet service gives its connections back to the other users of the database.
const IDLE_LIMIT: Duration = Duration::from_secs(600);
/// How often Postgres looks whether the client of a running statement is still there. Without it, what an abandoned
/// request had started would go on after its connection was closed, beyond the size of the pool.
const CLIENT_CHECK: Duration = Duration::from_secs(1);

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Carries no detail on purpose: the parser's message can repeat parts of the URL.
    #[error("the database URL is not a valid Postgres URL")]
    Url,
    #[error(
        "the database must be on this machine or its private network: the connection is not encrypted"
    )]
    Remote,
    #[error("the pool size must be between 1 and {MAX_POOL}")]
    PoolSize,
    #[error(
        "a pooled URL (port 6543 or pgbouncer=true) cannot carry the timeouts; use a direct one"
    )]
    Pooled,
}

/// How Postgres plans a prepared statement. sqlx names and caches its statements, and after five runs the default
/// mode may switch one to a plan made without the values, which cannot prove a partial index applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanCache {
    ForceCustom,
    Auto,
}

/// Whether to refuse a login that could read past the grants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleCheck {
    LeastPrivilege,
    /// Benchmarks and local tests only.
    Off,
}

#[derive(Clone)]
pub struct DbConfig {
    connect: PgConnectOptions,
    pub(crate) role_check: RoleCheck,
    pub(crate) max_connections: usize,
    pub(crate) idle_limit: Duration,
    plan_cache: PlanCache,
}

/// Names the target and never the password.
impl fmt::Debug for DbConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DbConfig")
            .field("host", &self.connect.get_host())
            .field("port", &self.connect.get_port())
            .field("max_connections", &self.max_connections)
            .field("plan_cache", &self.plan_cache)
            .finish_non_exhaustive()
    }
}

impl DbConfig {
    pub fn new(url: &str) -> Result<Self, ConfigError> {
        // `?schema=` and `?pgbouncer=` are Prisma's own words; sqlx would send unknown ones to the server.
        if url.contains(":6543") || url.contains("pgbouncer=true") {
            return Err(ConfigError::Pooled);
        }
        let connect = PgConnectOptions::from_str(url).map_err(|_| ConfigError::Url)?;
        if !is_near(connect.get_host()) {
            return Err(ConfigError::Remote);
        }
        Ok(Self {
            connect,
            role_check: RoleCheck::LeastPrivilege,
            max_connections: MAX_POOL,
            idle_limit: IDLE_LIMIT,
            plan_cache: PlanCache::ForceCustom,
        })
    }

    pub fn max_connections(mut self, max: usize) -> Result<Self, ConfigError> {
        if !(1..=MAX_POOL).contains(&max) {
            return Err(ConfigError::PoolSize);
        }
        self.max_connections = max;
        Ok(self)
    }

    #[must_use]
    pub fn idle_limit(mut self, limit: Duration) -> Self {
        self.idle_limit = limit;
        self
    }

    #[must_use]
    pub fn plan_cache(mut self, mode: PlanCache) -> Self {
        self.plan_cache = mode;
        self
    }

    #[must_use]
    pub fn role_check(mut self, check: RoleCheck) -> Self {
        self.role_check = check;
        self
    }

    pub(crate) fn connect_options(&self) -> PgConnectOptions {
        let plan_cache = match self.plan_cache {
            PlanCache::ForceCustom => "force_custom_plan",
            PlanCache::Auto => "auto",
        };
        self.connect.clone().application_name("eno-axum").options([
            (
                "statement_timeout",
                STATEMENT_TIMEOUT.as_millis().to_string(),
            ),
            (
                "idle_in_transaction_session_timeout",
                IDLE_IN_TRANSACTION.as_millis().to_string(),
            ),
            ("lock_timeout", LOCK_TIMEOUT.as_millis().to_string()),
            (
                "client_connection_check_interval",
                CLIENT_CHECK.as_millis().to_string(),
            ),
            ("plan_cache_mode", plan_cache.to_owned()),
            ("search_path", "public".to_owned()),
        ])
    }
}

/// sqlx is built without TLS, as Postgres runs beside the app. A socket path, a loopback or private address, or a name
/// without a dot (a container on the same Docker network).
fn is_near(host: &str) -> bool {
    let address = host.trim_start_matches('[').trim_end_matches(']');
    match address.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private(),
        Ok(IpAddr::V6(ip)) => ip.is_loopback() || ip.is_unique_local(),
        Err(_) => host.starts_with('/') || !host.contains('.'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_near_database_is_accepted() {
        for host in [
            "127.0.0.1",
            "[::1]",
            "localhost",
            "supabase-db",
            "172.18.0.4",
        ] {
            assert!(
                DbConfig::new(&format!("postgres://u:p@{host}:5432/d")).is_ok(),
                "{host}"
            );
        }
        for host in ["db.example.com", "203.0.113.9", "[2001:db8::1]"] {
            let refused = DbConfig::new(&format!("postgres://u:p@{host}:5432/d"));
            assert!(matches!(refused, Err(ConfigError::Remote)), "{host}");
        }
    }
}
