use std::{
    convert::Infallible,
    ops::{Deref, DerefMut},
    time::Duration,
};

use futures_util::future::BoxFuture;
use sqlx::PgConnection;
use tokio::time::timeout;

use crate::{
    Db, DbError, DbErrorKind,
    config::{LOCK_TIMEOUT, STATEMENT_TIMEOUT},
    pool::End,
    read::Bounds,
};

/// Prisma's default, which the TypeScript code is written against.
const DEFAULT_LIMIT: Duration = Duration::from_secs(5);
/// Prisma's `maxWait`.
const DEFAULT_WAIT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Isolation {
    #[default]
    ReadCommitted,
    Serializable,
}

#[derive(Clone, Copy, Debug)]
pub struct TxOptions {
    pub isolation: Isolation,
    /// From BEGIN to COMMIT, enforced by Postgres and by this process. Above [`LOCK_TIMEOUT`] it is also how long a statement in it may
    /// wait for a lock, and above [`STATEMENT_TIMEOUT`] how long one may run: a job that has two minutes must not give up after ten seconds.
    pub limit: Duration,
    /// For a free connection. The value TypeScript names as `maxWait`.
    pub wait: Duration,
    /// The longest time between two statements, for a transaction that waits for another server in between. `None`: what the connection
    /// is set to, `IDLE_TIMEOUT` in `config.rs`.
    pub idle: Option<Duration>,
}

impl TxOptions {
    /// The default with another limit: `{ timeout }` in TypeScript.
    #[must_use]
    pub fn limit(limit: Duration) -> Self {
        Self {
            limit,
            ..Self::default()
        }
    }
}

impl Default for TxOptions {
    fn default() -> Self {
        Self {
            isolation: Isolation::default(),
            limit: DEFAULT_LIMIT,
            wait: DEFAULT_WAIT,
            idle: None,
        }
    }
}

/// An open transaction. It derefs to the connection, so `sqlx` queries take `&mut **tx`.
///
/// Not `sqlx::Transaction`, whose COMMIT takes a round trip of its own. `sqlx`'s `begin()` must not be called on it: there
/// are no nested transactions, and the end would report [`DbErrorKind::CommitUnknown`].
pub struct Tx<'c>(&'c mut PgConnection);

impl Deref for Tx<'_> {
    type Target = PgConnection;
    fn deref(&self) -> &PgConnection {
        self.0
    }
}

impl DerefMut for Tx<'_> {
    fn deref_mut(&mut self) -> &mut PgConnection {
        self.0
    }
}

/// How a rehearsal ends: always as an error, which is what rolls it back.
enum Rehearsed<T, E> {
    Ended(Result<T, E>),
    Broken(DbError),
}

impl<T, E> From<DbError> for Rehearsed<T, E> {
    fn from(error: DbError) -> Self {
        Self::Broken(error)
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

    /// What `body` answers when nothing of it stays: a transaction that is always rolled back.
    ///
    /// Everything in it is one transaction, also what the real run does in several.
    pub async fn rehearse<T, E, F>(&self, options: TxOptions, body: F) -> Result<T, E>
    where
        F: for<'t> FnOnce(&'t mut Tx<'_>) -> BoxFuture<'t, Result<T, E>> + Send + 'static,
        T: Send + 'static,
        E: From<DbError> + Send + 'static,
    {
        let run = self.transaction_with(options, move |tx| {
            Box::pin(async move { Err::<Infallible, _>(Rehearsed::Ended(body(tx).await)) })
        });
        match run.await {
            Ok(never) => match never {},
            Err(Rehearsed::Ended(answer)) => answer,
            Err(Rehearsed::Broken(error)) => Err(error.into()),
        }
    }

    async fn run_transaction<T, E, F>(&self, options: TxOptions, body: F) -> Result<T, E>
    where
        F: for<'t> FnOnce(&'t mut Tx<'_>) -> BoxFuture<'t, Result<T, E>> + Send,
        E: From<DbError>,
    {
        let limit = options.limit;
        // A panic, a timeout or an early return below drops the lease, which closes the connection and so rolls back.
        let mut lease = self.lease(Bounds::transaction(options.wait)).await?;
        let conn = lease.conn()?;
        if let Err(error) = begin(conn, options).await {
            if error.kind() == DbErrorKind::Connection {
                lease.lost();
            }
            return Err(error.into());
        }
        match timeout(limit, body(&mut Tx(conn))).await {
            Ok(Ok(value)) => {
                let committed = commit(conn, limit).await;
                let end = match &committed {
                    Ok(()) => End::Clean,
                    Err(error) if error.sqlstate().is_some() => roll_back(conn, limit).await,
                    Err(_) => End::Broken,
                };
                lease.end(end);
                committed?;
                Ok(value)
            }
            Ok(Err(error)) => {
                // Wait for it: when the caller sees the error, the locks are free.
                let end = roll_back(conn, limit).await;
                lease.end(end);
                Err(error)
            }
            // Postgres ends the session at the same limit, so the locks go even if this process is stuck.
            Err(_) => Err(DbError::of(DbErrorKind::TransactionTimeout).into()),
        }
    }
}

async fn begin(conn: &mut PgConnection, options: TxOptions) -> Result<(), DbError> {
    let default = options.limit == DEFAULT_LIMIT && options.idle.is_none();
    // One round trip for BEGIN and the server's own limit. Postgres starts that clock at the first value it gets
    // and does not move it afterwards, so any other limit has to be the first.
    let begin = sqlx::raw_sql(match (options.isolation, default) {
        (Isolation::ReadCommitted, true) => "BEGIN; SET LOCAL transaction_timeout = 5000",
        (Isolation::ReadCommitted, false) => "BEGIN",
        (Isolation::Serializable, true) => {
            "BEGIN ISOLATION LEVEL SERIALIZABLE; SET LOCAL transaction_timeout = 5000"
        }
        (Isolation::Serializable, false) => "BEGIN ISOLATION LEVEL SERIALIZABLE",
    });
    // Nothing is lost when no answer comes: the work has not begun.
    let silent = |_| DbError::of(DbErrorKind::TransactionTimeout);
    timeout(options.limit, begin.execute(&mut *conn))
        .await
        .map_err(silent)??;
    if !default {
        let ms = |time: Duration| time.as_millis().to_string();
        let lock = (options.limit > LOCK_TIMEOUT).then(|| ms(options.limit));
        let statement = (options.limit > STATEMENT_TIMEOUT).then(|| ms(options.limit));
        // NULL leaves the connection's own value.
        let set = sqlx::query!(
            r#"SELECT set_config('transaction_timeout', $1, true) AS "limit",
                      set_config('lock_timeout', coalesce($2, current_setting('lock_timeout')), true) AS "lock",
                      set_config('statement_timeout', coalesce($4, current_setting('statement_timeout')), true) AS "statement",
                      set_config('idle_in_transaction_session_timeout',
                                 coalesce($3, current_setting('idle_in_transaction_session_timeout')), true) AS "idle""#,
            ms(options.limit),
            lock,
            options.idle.map(ms),
            statement,
        );
        timeout(options.limit, set.fetch_one(conn))
            .await
            .map_err(silent)??;
    }
    Ok(())
}

async fn commit(conn: &mut PgConnection, limit: Duration) -> Result<(), DbError> {
    // After a failed statement Postgres answers COMMIT with a ROLLBACK and no error, so a body that swallowed the
    // failure would report success with nothing saved. SAVEPOINT fails then, and also if the body ended the transaction
    // itself, and Postgres skips the rest of a text after an error. One text, so one round trip.
    let end = sqlx::raw_sql("SAVEPOINT eno_end; COMMIT");
    match timeout(limit, end.execute(conn)).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(error)) => {
            let error = DbError::from(error);
            // An SQLSTATE (a deferred constraint, a serialization failure) means Postgres answered and rolled back.
            // Without one, or when the server was going down, or without a transaction to end (25P01), nobody knows.
            let known = error.kind() != DbErrorKind::Connection
                && error.sqlstate().is_some_and(|code| code != "25P01");
            Err(if known {
                error
            } else {
                DbError::of(DbErrorKind::CommitUnknown)
            })
        }
        Err(_) => Err(DbError::of(DbErrorKind::CommitUnknown)),
    }
}

async fn roll_back(conn: &mut PgConnection, limit: Duration) -> End {
    match timeout(limit, sqlx::raw_sql("ROLLBACK").execute(conn)).await {
        Ok(Ok(_)) => End::Clean,
        _ => End::Broken,
    }
}
