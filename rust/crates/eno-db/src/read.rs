use std::{fmt, time::Duration};

use futures_util::{
    FutureExt, StreamExt, TryFutureExt, TryStreamExt,
    future::BoxFuture,
    stream::{self, BoxStream},
};
use sqlx::{
    Either, Execute, Executor, PgConnection, Postgres, SqlStr,
    postgres::{PgQueryResult, PgRow, PgStatement, PgTypeInfo},
};
use tokio::time::{Instant, timeout_at};

use crate::{
    Db, DbError, DbErrorKind,
    config::{LOCK_TIMEOUT, STATEMENT_TIMEOUT},
    halt::gave_up,
    pool::{End, Lease},
};

/// How long one statement may take, seen from here.
///
/// `total - wait` is longer than the server's own limit for that statement, so Postgres gives up first and says so. What
/// this one catches is a server that says nothing; then a write may or may not have been saved.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounds {
    /// For a connection.
    pub(crate) wait: Duration,
    /// From the start to the last row.
    pub(crate) total: Duration,
    /// After this long Postgres has ended the statement itself, unless the connection is silent.
    server: Duration,
    /// May use the place that is kept free of page reads and transactions.
    pub(crate) short: bool,
}

impl Bounds {
    /// What a route reads. `statement_timeout` is 30 s; a read that waited long gets what is left.
    pub(crate) const READ: Self = Self::secs(30, 32, STATEMENT_TIMEOUT, false);
    /// One counter or key: it can wait for one row lock, and `lock_timeout` is 10 s.
    pub(crate) const CALL: Self = Self::secs(3, 15, LOCK_TIMEOUT, true);
    /// Several keys, so several locks one after the other, or a write of any size: `statement_timeout` ends it.
    pub(crate) const BATCH: Self = Self::secs(3, 35, STATEMENT_TIMEOUT, false);
    pub(crate) const PROBE: Self = Self::secs(2, 4, Duration::from_secs(1), true);

    /// [`Bounds::READ`] with less time in all.
    fn read_within(limit: Duration) -> Self {
        Self {
            wait: Self::READ.wait.min(limit / 2),
            total: Self::READ.total.min(limit),
            ..Self::READ
        }
    }

    /// A transaction has limits of its own once it has begun.
    pub(crate) const fn transaction(wait: Duration) -> Self {
        Self { wait, ..Self::READ }
    }

    const fn secs(wait: u64, total: u64, server: Duration, short: bool) -> Self {
        Self {
            wait: Duration::from_secs(wait),
            total: Duration::from_secs(total),
            server,
            short,
        }
    }
}

/// Runs one statement on the pool. The connection is clean afterwards: only a prepared statement
/// that starts with a word of [`READS`] (or, if asked for, [`WRITES`]) is sent, and all of its answer is read. For anything else there is
/// [`Db::transaction`].
#[derive(Clone, Copy)]
pub(crate) struct Within<'a> {
    db: &'a Db,
    bounds: Bounds,
    /// See [`Db::one_write`].
    writes: bool,
}

impl fmt::Debug for Within<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.bounds.fmt(f)
    }
}

/// A single one of these is a transaction of its own: Postgres saves all of it or nothing, and leaves nothing open.
const WRITES: [&str; 3] = ["insert", "update", "delete"];
/// None of them can leave a transaction open. `sql-lint.mjs` refuses the functions that would leave a setting or a lock.
const READS: [&str; 4] = ["select", "with", "values", "explain"];

fn starts_with(words: &[&str], sql: &str) -> bool {
    let mut rest = sql.trim_start();
    while let Some(comment) = rest.strip_prefix("--") {
        rest = comment
            .split_once('\n')
            .map_or("", |(_, next)| next)
            .trim_start();
    }
    let word = rest
        .split(|c: char| !c.is_ascii_alphabetic())
        .next()
        .unwrap_or_default();
    words.iter().any(|known| known.eq_ignore_ascii_case(word))
}

fn refused(what: &str) -> sqlx::Error {
    sqlx::Error::Protocol(format!("{what}: use a transaction"))
}

type Step = Either<PgQueryResult, PgRow>;

impl Db {
    pub(crate) fn within(&self, bounds: Bounds) -> Within<'_> {
        Within {
            db: self,
            bounds,
            writes: false,
        }
    }

    fn page_read(&self) -> Within<'_> {
        self.within(self.limit.map_or(Bounds::READ, Bounds::read_within))
    }

    /// One INSERT, UPDATE or DELETE on its own, in one round trip instead of a transaction's three. Two writes that belong together, or
    /// a write that depends on a read, need [`Db::transaction`].
    ///
    /// If no answer comes the row may be saved or not. Run it inside [`Db::run_to_end`]: a visitor who leaves would cut it short.
    #[must_use]
    pub fn one_write(&self) -> impl Executor<'_, Database = Postgres> {
        Within {
            db: self,
            bounds: Bounds::BATCH,
            writes: true,
        }
    }
}

impl Within<'_> {
    /// [`Within::run`], and [`crate::watch`] hears what stopped it.
    async fn noted<'q, E: Execute<'q, Postgres>>(self, query: E) -> Result<Vec<Step>, sqlx::Error> {
        if gave_up() && !self.bounds.short {
            return Err(DbError::of(DbErrorKind::PoolTimeout).into_sqlx());
        }
        self.run(query).await.map_err(|error| {
            let error = DbError::from(error);
            error.note();
            error.into_sqlx()
        })
    }

    async fn run<'q, E: Execute<'q, Postgres>>(
        self,
        mut query: E,
    ) -> Result<Vec<Step>, sqlx::Error> {
        let arguments = query
            .take_arguments()
            .map_err(sqlx::Error::Encode)?
            .ok_or_else(|| refused("a statement that is not prepared"))?;
        let persistent = query.persistent();
        let sql = query.sql();
        let fits = starts_with(&READS, sql.as_str());
        if !fits && !(self.writes && starts_with(&WRITES, sql.as_str())) {
            return Err(refused("not a read"));
        }
        let deadline = Instant::now() + self.bounds.total;
        let mut lease = self
            .db
            .lease(self.bounds)
            .await
            .map_err(DbError::into_sqlx)?
            .if_dropped(End::Dropped);
        let sent = Instant::now();
        let answer = {
            let conn: &mut PgConnection = lease.conn().map_err(DbError::into_sqlx)?;
            let query = sqlx::query_with(sql, arguments).persistent(persistent);
            let steps = Executor::fetch_many(conn, query).try_collect();
            timeout_at(deadline, steps).await
        };
        let silent = sent.elapsed() >= self.bounds.server;
        let cut_off = || {
            if silent {
                no_answer()
            } else if self.bounds.total < self.bounds.server {
                // It had at least half of its time to run.
                DbError::of(DbErrorKind::StatementTimeout).into_sqlx()
            } else {
                no_time()
            }
        };
        finish(lease, answer.unwrap_or_else(|_| Err(cut_off())))
    }
}

fn no_answer() -> sqlx::Error {
    sqlx::Error::Io(std::io::ErrorKind::TimedOut.into())
}

/// Most of the time went into waiting for a connection, and nothing is wrong with the one it got.
fn no_time() -> sqlx::Error {
    sqlx::Error::PoolTimedOut
}

/// Any answer from Postgres, an error included, shows that the connection works.
fn finish<T>(lease: Lease, answer: Result<T, sqlx::Error>) -> Result<T, sqlx::Error> {
    match &answer {
        Ok(_) => lease.end(End::Clean),
        Err(sqlx::Error::Database(error)) if !fatal(error.code().as_deref()) => {
            lease.end(End::Clean);
        }
        Err(sqlx::Error::Database(_) | sqlx::Error::Io(_)) => lease.lost(),
        Err(_) => lease.end(End::Broken),
    }
    answer
}

/// 57P…: Postgres is ending this session.
fn fatal(code: Option<&str>) -> bool {
    code.is_none_or(|code| code.starts_with("57P") || code.starts_with("08"))
}

impl<'c> Executor<'c> for Within<'c> {
    type Database = Postgres;

    fn fetch_many<'e, 'q: 'e, E>(self, query: E) -> BoxStream<'e, Result<Step, sqlx::Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        self.noted(query)
            .map_ok(|steps| stream::iter(steps.into_iter().map(Ok)))
            .try_flatten_stream()
            .boxed()
    }

    // The whole answer here too: what `sqlx` leaves unread after the first row, an error in it included, would meet the
    // next request.
    fn fetch_optional<'e, 'q: 'e, E>(
        self,
        query: E,
    ) -> BoxFuture<'e, Result<Option<PgRow>, sqlx::Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        self.noted(query)
            .map_ok(|steps| steps.into_iter().find_map(Either::right))
            .boxed()
    }

    fn prepare_with<'e>(
        self,
        _: SqlStr,
        _: &'e [PgTypeInfo],
    ) -> BoxFuture<'e, Result<PgStatement, sqlx::Error>>
    where
        'c: 'e,
    {
        async { Err(refused("prepare")) }.boxed()
    }

    fn describe<'e>(self, _: SqlStr) -> BoxFuture<'e, Result<sqlx::Describe<Postgres>, sqlx::Error>>
    where
        'c: 'e,
    {
        async { Err(refused("describe")) }.boxed()
    }
}

/// The door for routes: `sqlx::query_as!(…).fetch_all(&db)`. Every such read ends in 32 seconds at the latest, or in the time
/// of [`Db::with_limit`].
impl<'c> Executor<'c> for &'c Db {
    type Database = Postgres;

    fn fetch_many<'e, 'q: 'e, E>(self, query: E) -> BoxStream<'e, Result<Step, sqlx::Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        self.page_read().fetch_many(query)
    }

    fn fetch_optional<'e, 'q: 'e, E>(
        self,
        query: E,
    ) -> BoxFuture<'e, Result<Option<PgRow>, sqlx::Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        self.page_read().fetch_optional(query)
    }

    fn prepare_with<'e>(
        self,
        sql: SqlStr,
        parameters: &'e [PgTypeInfo],
    ) -> BoxFuture<'e, Result<PgStatement, sqlx::Error>>
    where
        'c: 'e,
    {
        self.page_read().prepare_with(sql, parameters)
    }

    fn describe<'e>(
        self,
        sql: SqlStr,
    ) -> BoxFuture<'e, Result<sqlx::Describe<Postgres>, sqlx::Error>>
    where
        'c: 'e,
    {
        self.page_read().describe(sql)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reads_go_without_a_transaction() {
        for sql in [
            "SELECT 1",
            " -- why\n  with x as (select 1) select 1",
            "values(1)",
        ] {
            assert!(starts_with(&READS, sql), "{sql}");
        }
        for sql in [
            "BEGIN",
            "SET x = 1",
            "UPDATE a SET b = 1",
            "selection",
            "-- SELECT",
            "",
            "LISTEN a",
            "/* a */ SELECT 1",
        ] {
            assert!(!starts_with(&READS, sql), "{sql}");
        }
    }

    #[test]
    fn postgres_gives_up_before_a_write_does() {
        for bounds in [Bounds::CALL, Bounds::BATCH] {
            assert!(bounds.total - bounds.wait > bounds.server, "{bounds:?}");
        }
        assert!(Bounds::READ.total > STATEMENT_TIMEOUT);
    }
}
