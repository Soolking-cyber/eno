use std::{fmt, str::FromStr, time::Duration};

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

/// Two apps share 100 connections with Supabase's own services, and a deploy adds the build's workers.
pub const MAX_POOL: u32 = 8;

/// The same bound the TypeScript server sets (`src/lib/db-pool-config.ts`).
const STATEMENT_TIMEOUT: Duration = Duration::from_secs(30);
const IDLE_IN_TRANSACTION: Duration = Duration::from_secs(10);
/// A busy connection is free again after `STATEMENT_TIMEOUT` at the latest, so a longer wait is an outage.
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Carries no detail on purpose: the parser's message can repeat parts of the URL.
    #[error("the database URL is not a valid Postgres URL")]
    Url,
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
    max_connections: u32,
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
        Ok(Self {
            connect,
            role_check: RoleCheck::LeastPrivilege,
            max_connections: 6,
            plan_cache: PlanCache::ForceCustom,
        })
    }

    pub fn max_connections(mut self, max: u32) -> Result<Self, ConfigError> {
        if !(1..=MAX_POOL).contains(&max) {
            return Err(ConfigError::PoolSize);
        }
        self.max_connections = max;
        Ok(self)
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
            ("plan_cache_mode", plan_cache.to_owned()),
            ("search_path", "public".to_owned()),
        ])
    }

    pub(crate) fn pool_options(&self) -> PgPoolOptions {
        PgPoolOptions::new()
            .max_connections(self.max_connections)
            .acquire_timeout(ACQUIRE_TIMEOUT)
            .idle_timeout(Duration::from_secs(600))
            .max_lifetime(Duration::from_secs(1800))
            // sqlx would ping before every use, one round trip per query. Only a rested connection is worth asking.
            .test_before_acquire(false)
            .before_acquire(|conn, meta| {
                Box::pin(async move {
                    if meta.idle_for > Duration::from_secs(5) {
                        sqlx::Connection::ping(conn).await?;
                    }
                    Ok(true)
                })
            })
    }
}
