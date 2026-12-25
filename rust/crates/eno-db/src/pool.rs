use std::{future::Future, time::Duration};

use sqlx::PgPool;
use tokio_util::task::TaskTracker;

use crate::{DbConfig, DbError, DbErrorKind, RoleCheck};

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

    /// For single reads. A write goes through [`Db::transaction`] or [`Db::run_to_end`].
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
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
