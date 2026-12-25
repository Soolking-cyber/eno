use std::{future::Future, time::Duration};

use sqlx::{PgConnection, PgPool, Postgres, pool::PoolConnection};
use tokio_util::task::TaskTracker;

use crate::{DbConfig, DbError, DbErrorKind, RoleCheck};

/// For the limiter and the key-value store. Longer than `lock_timeout`, the only thing they can wait for in Postgres:
/// it gives up first, so this one means the connection is silent, and a write may or may not have been saved.
const CALL_LIMIT: Duration = Duration::from_secs(12);

/// Clone it freely: every clone is the same pool.
#[derive(Clone)]
pub struct Db {
    pub(crate) pool: PgPool,
    tasks: TaskTracker,
}

impl Db {
    pub async fn connect(config: &DbConfig) -> Result<Self, DbError> {
        let pool = config
            .pool_options()
            .connect_with(config.connect_options())
            .await?;
        if config.role_check == RoleCheck::LeastPrivilege {
            refuse_powerful_role(&pool).await?;
        }
        Ok(Self {
            pool,
            tasks: TaskTracker::new(),
        })
    }

    /// For single reads. sqlx waits for an answer without a limit, so a route needs its own. A write goes through [`Db::transaction`] or [`Db::run_to_end`].
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub(crate) async fn lease(&self) -> Result<Lease, DbError> {
        Ok(Lease {
            conn: self.pool.acquire().await?,
            clean: false,
        })
    }

    /// Runs `work` in its own task and waits for it. axum drops a handler when the visitor closes the page; work
    /// started here still finishes, as it does in a Next route.
    pub async fn run_to_end<T, E, F>(&self, work: F) -> Result<T, E>
    where
        F: Future<Output = Result<T, E>> + Send + 'static,
        T: Send + 'static,
        E: From<DbError> + Send + 'static,
    {
        match self.tasks.spawn(work).await {
            Ok(result) => result,
            Err(_) => Err(DbError::of(DbErrorKind::Panicked).into()),
        }
    }

    /// Call after the HTTP server has stopped: waits for work whose visitor has left, then closes the pool.
    /// `false` if `limit` ran out first.
    pub async fn shutdown(&self, limit: Duration) -> bool {
        self.tasks.close();
        let finished = tokio::time::timeout(limit, self.tasks.wait()).await.is_ok();
        let _ = tokio::time::timeout(limit, self.pool.close()).await;
        finished
    }
}

/// Returns the connection to the pool only after work that ended cleanly, and closes it otherwise, which rolls an open transaction back. The
/// pool tests a returned connection and waits for the answer without a limit, so one that went silent would take its
/// place in the pool for good. That can still happen if it goes silent during the test itself.
pub(crate) struct Lease {
    pub(crate) conn: PoolConnection<Postgres>,
    pub(crate) clean: bool,
}

impl Lease {
    pub(crate) fn conn(&mut self) -> &mut PgConnection {
        &mut self.conn
    }

    /// Any answer from Postgres, an error included, shows the connection works.
    pub(crate) fn done<T>(mut self, result: Result<T, DbError>) -> Result<T, DbError> {
        self.clean = match &result {
            Ok(_) => true,
            Err(error) => error.sqlstate().is_some(),
        };
        result
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if !self.clean {
            self.conn.close_on_drop();
        }
    }
}

/// Waits for Postgres at most `limit`; silence is reported as `silence`.
pub(crate) async fn answered<T>(
    limit: Duration,
    silence: DbErrorKind,
    call: impl Future<Output = Result<T, sqlx::Error>>,
) -> Result<T, DbError> {
    match tokio::time::timeout(limit, call).await {
        Ok(result) => Ok(result?),
        Err(_) => Err(DbError::of(silence)),
    }
}

/// One short call.
pub(crate) async fn call<T>(
    work: impl Future<Output = Result<T, sqlx::Error>>,
) -> Result<T, DbError> {
    answered(CALL_LIMIT, DbErrorKind::Connection, work).await
}

/// A wrong secret (the TypeScript app's login) must stop the start, not quietly remove the protection.
async fn refuse_powerful_role(pool: &PgPool) -> Result<(), DbError> {
    let powerful = sqlx::query_scalar!(
        r#"SELECT (rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb OR rolreplication
                   OR EXISTS (SELECT 1 FROM pg_auth_members WHERE member = r.oid)
                   OR EXISTS (SELECT 1 FROM pg_class WHERE relowner = r.oid)) AS "powerful!"
             FROM pg_roles r WHERE rolname = current_user"#
    )
    .fetch_one(pool)
    .await?;
    if powerful {
        return Err(DbError::of(DbErrorKind::RoleTooPowerful));
    }
    Ok(())
}
