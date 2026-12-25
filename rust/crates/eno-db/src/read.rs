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
    Db, DbError,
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
}

impl Bounds {
    /// What a route reads. `statement_timeout` is 30 s; a read that waited long gets what is left.
    pub(crate) const READ: Self = Self::secs(30, 32);
    /// One counter or key: it can wait for one row lock, and `lock_timeout` is 10 s.
    pub(crate) const CALL: Self = Self::secs(3, 15);
    /// Several keys, so several locks one after the other: `statement_timeout` ends it.
    pub(crate) const BATCH: Self = Self::secs(3, 35);
    pub(crate) const PROBE: Self = Self::secs(2, 4);

    const fn secs(wait: u64, total: u64) -> Self {
        Self {
            wait: Duration::from_secs(wait),
            total: Duration::from_secs(total),
        }
    }
}

/// Runs one statement on the pool. The connection is clean afterwards: only a prepared statement
/// that starts with a word of [`READS`] is sent, and all of its answer is read. For anything else there is
/// [`Db::transaction`].
#[derive(Clone, Copy)]
pub(crate) struct Within<'a> {
    db: &'a Db,
    bounds: Bounds,
}

impl fmt::Debug for Within<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.bounds.fmt(f)
    }
}

/// None of them can leave a transaction open. `sql-lint.mjs` refuses the functions that would leave a setting or a lock.
const READS: [&str; 4] = ["select", "with", "values", "explain"];

fn is_read(sql: &str) -> bool {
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
    READS.iter().any(|read| read.eq_ignore_ascii_case(word))
}

fn refused(what: &str) -> sqlx::Error {
    sqlx::Error::Protocol(format!("{what}: use a transaction"))
}

type Step = Either<PgQueryResult, PgRow>;

impl Db {
    pub(crate) fn within(&self, bounds: Bounds) -> Within<'_> {
        Within { db: self, bounds }
    }
}

impl Within<'_> {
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
        if !is_read(sql.as_str()) {
            return Err(refused("not a read"));
        }
        let deadline = Instant::now() + self.bounds.total;
        let mut lease = self
            .db
            .lease(self.bounds.wait)
            .await
            .map_err(DbError::into_sqlx)?
            .if_dropped(End::Dropped);
        let answer = {
            let conn: &mut PgConnection = lease.conn().map_err(DbError::into_sqlx)?;
            let query = sqlx::query_with(sql, arguments).persistent(persistent);
            let steps = Executor::fetch_many(conn, query).try_collect();
            timeout_at(deadline, steps).await
        };
        finish(lease, answer.unwrap_or_else(|_| Err(silent())))
    }
}

fn silent() -> sqlx::Error {
    sqlx::Error::Io(std::io::ErrorKind::TimedOut.into())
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
        self.run(query)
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
        self.run(query)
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

/// The door for routes: `sqlx::query_as!(…).fetch_all(&db)`. Every such read ends in 32 seconds at the latest.
impl<'c> Executor<'c> for &'c Db {
    type Database = Postgres;

    fn fetch_many<'e, 'q: 'e, E>(self, query: E) -> BoxStream<'e, Result<Step, sqlx::Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        self.within(Bounds::READ).fetch_many(query)
    }

    fn fetch_optional<'e, 'q: 'e, E>(
        self,
        query: E,
    ) -> BoxFuture<'e, Result<Option<PgRow>, sqlx::Error>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        self.within(Bounds::READ).fetch_optional(query)
    }

    fn prepare_with<'e>(
        self,
        sql: SqlStr,
        parameters: &'e [PgTypeInfo],
    ) -> BoxFuture<'e, Result<PgStatement, sqlx::Error>>
    where
        'c: 'e,
    {
        self.within(Bounds::READ).prepare_with(sql, parameters)
    }

    fn describe<'e>(
        self,
        sql: SqlStr,
    ) -> BoxFuture<'e, Result<sqlx::Describe<Postgres>, sqlx::Error>>
    where
        'c: 'e,
    {
        self.within(Bounds::READ).describe(sql)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{LOCK_TIMEOUT, STATEMENT_TIMEOUT};

    #[test]
    fn only_reads_go_without_a_transaction() {
        for sql in [
            "SELECT 1",
            " -- why\n  with x as (select 1) select 1",
            "values(1)",
        ] {
            assert!(is_read(sql), "{sql}");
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
            assert!(!is_read(sql), "{sql}");
        }
    }

    #[test]
    fn postgres_gives_up_before_a_write_does() {
        let left = |b: Bounds| b.total - b.wait;
        assert!(left(Bounds::CALL) > LOCK_TIMEOUT);
        assert!(left(Bounds::BATCH) > STATEMENT_TIMEOUT);
        assert!(Bounds::READ.total > STATEMENT_TIMEOUT);
    }
}
