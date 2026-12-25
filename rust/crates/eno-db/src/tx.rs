use std::{
    ops::{Deref, DerefMut},
    time::Duration,
};

use futures_util::future::BoxFuture;
use sqlx::{Connection, PgConnection, Postgres, Transaction, pool::PoolConnection};
use tokio::time::timeout;

use crate::{Db, DbError, DbErrorKind};

/// Prisma's default, which the TypeScript code is written against.
const DEFAULT_LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Isolation {
    #[default]
    ReadCommitted,
    Serializable,
}

#[derive(Clone, Copy, Debug)]
pub struct TxOptions {
    pub isolation: Isolation,
    /// From BEGIN to COMMIT, enforced by Postgres and by this process.
    pub limit: Duration,
}

impl Default for TxOptions {
    fn default() -> Self {
        Self {
            isolation: Isolation::default(),
            limit: DEFAULT_LIMIT,
        }
    }
}

/// An open transaction. It derefs to the connection, so `sqlx` queries take `&mut **tx`.
pub struct Tx<'c>(Transaction<'c, Postgres>);

impl Deref for Tx<'_> {
    type Target = PgConnection;
    fn deref(&self) -> &PgConnection {
        &self.0
    }
}

impl DerefMut for Tx<'_> {
    fn deref_mut(&mut self) -> &mut PgConnection {
        &mut self.0
    }
}

/// Returns the connection to the pool only after a transaction that ended cleanly, and closes it otherwise, which
/// rolls back. The pool tests a returned connection and waits for the answer without a limit, so one that went silent
/// would take its place in the pool for good.
struct Lease {
    conn: PoolConnection<Postgres>,
    clean: bool,
}

impl Drop for Lease {
    fn drop(&mut self) {
        if !self.clean {
            self.conn.close_on_drop();
        }
    }
}

impl Db {
    /// Runs `body` in a transaction of at most five seconds: `Ok` commits, `Err` rolls back.
    ///
    /// It runs in its own task, so a visitor who leaves cannot stop it half way.
    pub async fn transaction<T, E, F>(&self, body: F) -> Result<T, E>
    where
        F: for<'t> FnOnce(&'t mut Tx<'_>) -> BoxFuture<'t, Result<T, E>> + Send + 'static,
        T: Send + 'static,
        E: From<DbError> + Send + 'static,
    {
        self.transaction_with(TxOptions::default(), body).await
    }

    pub async fn transaction_with<T, E, F>(&self, options: TxOptions, body: F) -> Result<T, E>
    where
        F: for<'t> FnOnce(&'t mut Tx<'_>) -> BoxFuture<'t, Result<T, E>> + Send + 'static,
        T: Send + 'static,
        E: From<DbError> + Send + 'static,
    {
        let db = self.clone();
        self.run_to_end(async move { db.run_transaction(options, body).await })
            .await
    }

    async fn run_transaction<T, E, F>(&self, options: TxOptions, body: F) -> Result<T, E>
    where
        F: for<'t> FnOnce(&'t mut Tx<'_>) -> BoxFuture<'t, Result<T, E>> + Send,
        E: From<DbError>,
    {
        let mut lease = Lease {
            conn: self.pool.acquire().await.map_err(DbError::from)?,
            clean: false,
        };
        let mut tx = begin(&mut lease.conn, options).await?;
        match timeout(options.limit, body(&mut tx)).await {
            Ok(Ok(value)) => {
                commit(tx, options.limit).await?;
                lease.clean = true;
                Ok(value)
            }
            Ok(Err(error)) => {
                // Wait for it: when the caller sees the error, the locks are free.
                let back = timeout(options.limit, tx.0.rollback()).await;
                lease.clean = matches!(back, Ok(Ok(())));
                Err(error)
            }
            // Postgres ends the session at the same limit, so the locks go even if this process is stuck.
            Err(_) => Err(DbError::of(DbErrorKind::TransactionTimeout).into()),
        }
    }
}

async fn begin(conn: &mut PgConnection, options: TxOptions) -> Result<Tx<'_>, DbError> {
    let default = options.limit == DEFAULT_LIMIT;
    // One round trip for BEGIN and the server's own limit. Postgres starts that clock at the first value it gets
    // and does not move it afterwards, so any other limit has to be the first.
    let begin = conn.begin_with(match (options.isolation, default) {
        (Isolation::ReadCommitted, true) => "BEGIN; SET LOCAL transaction_timeout = 5000",
        (Isolation::ReadCommitted, false) => "BEGIN",
        (Isolation::Serializable, true) => {
            "BEGIN ISOLATION LEVEL SERIALIZABLE; SET LOCAL transaction_timeout = 5000"
        }
        (Isolation::Serializable, false) => "BEGIN ISOLATION LEVEL SERIALIZABLE",
    });
    let mut tx = answered(options.limit, begin).await?;
    if !default {
        let limit = options.limit.as_millis().to_string();
        let set = sqlx::query!("SELECT set_config('transaction_timeout', $1, true)", limit);
        answered(options.limit, set.fetch_one(&mut *tx)).await?;
    }
    Ok(Tx(tx))
}

/// A transaction that has not committed is lost with its connection, so silence means the limit was reached.
async fn answered<T>(
    limit: Duration,
    call: impl Future<Output = Result<T, sqlx::Error>>,
) -> Result<T, DbError> {
    match timeout(limit, call).await {
        Ok(result) => Ok(result?),
        Err(_) => Err(DbError::of(DbErrorKind::TransactionTimeout)),
    }
}

async fn commit(mut tx: Tx<'_>, limit: Duration) -> Result<(), DbError> {
    // After a failed statement Postgres answers COMMIT with a ROLLBACK and no error, so a body that swallowed the
    // failure would report success with nothing saved. This statement fails then.
    answered(limit, sqlx::raw_sql("SELECT 1").execute(&mut *tx.0)).await?;
    match timeout(limit, tx.0.commit()).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => {
            let error = DbError::from(error);
            // An SQLSTATE (a deferred constraint, a serialization failure) means Postgres answered and rolled back.
            // Without one, or when the server was going down, nobody knows.
            Err(
                if error.sqlstate().is_some() && error.kind() != DbErrorKind::Connection {
                    error
                } else {
                    DbError::of(DbErrorKind::CommitUnknown)
                },
            )
        }
        Err(_) => Err(DbError::of(DbErrorKind::CommitUnknown)),
    }
}
