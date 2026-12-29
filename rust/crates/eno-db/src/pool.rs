use std::{
    fmt,
    future::Future,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use deadpool::managed::{
    Manager, Metrics, Object, Pool, PoolError, QueueMode, RecycleResult, WeakPool,
};
use sqlx::{Connection, PgConnection, postgres::PgConnectOptions};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{DbConfig, DbError, DbErrorKind, RoleCheck, read::Bounds};

/// A connection that rested this long is asked whether it still answers before it is used.
const RESTED: Duration = Duration::from_secs(1);
/// How long that answer may take. The server is next door; a new connection is cheaper than waiting longer.
const PING_LIMIT: Duration = Duration::from_secs(1);
/// How long a connection whose request was dropped gets to finish that statement.
const SETTLE_LIMIT: Duration = Duration::from_secs(5);
/// Prepared statements and the server's caches grow with a connection's age.
const MAX_AGE: Duration = Duration::from_secs(1800);

/// The pool: `sqlx` connections in `deadpool`.
///
/// Not `sqlx::Pool`: that sends one more round trip each time a connection comes back, before anybody else may have it,
/// which halves what a busy pool can do, and it waits for the answer without a limit. Here [`Lease`] knows how the work
/// ended, so a connection is only questioned when there is a reason to.
#[derive(Clone)]
pub struct Db {
    pool: Pool<Connector>,
    /// One place fewer than the pool has: with every place in slow pages, a rate limit could not count and would let
    /// the requests pass that fill it.
    long: Arc<Semaphore>,
    /// See [`Db::with_share`]. The narrowest first.
    shares: Arc<[Arc<Semaphore>]>,
    /// See [`Db::with_limit`].
    pub(crate) limit: Option<Duration>,
    /// How many wait at `long` now.
    queued: Arc<AtomicUsize>,
    tasks: TaskTracker,
    stopping: CancellationToken,
}

/// `sqlx` asks for it. Shows nothing of the target.
impl fmt::Debug for Db {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Db")
            .field("pool", &self.pool.status())
            .finish_non_exhaustive()
    }
}

impl Db {
    /// Must be called in a Tokio runtime. Connects nowhere yet, so a service starts, and says it is not ready, while its
    /// database is away.
    pub fn open(config: &DbConfig) -> Result<Self, DbError> {
        let connector = Connector {
            options: config.connect_options(),
            role_check: config.role_check,
            stale: Mutex::new(None),
        };
        let pool = Pool::builder(connector)
            .max_size(config.max_connections)
            // The one used last is warm and needs no question.
            .queue_mode(QueueMode::Lifo)
            .build()
            .map_err(|_| DbError::of(DbErrorKind::Other))?;
        tokio::spawn(release_idle(pool.weak(), config.idle_limit));
        Ok(Self {
            pool,
            long: Arc::new(Semaphore::new(
                config.max_connections.saturating_sub(1).max(1),
            )),
            shares: Arc::default(),
            limit: None,
            queued: Arc::default(),
            tasks: TaskTracker::new(),
            stopping: CancellationToken::new(),
        })
    }

    /// The same pool for callers who together hold at most `places` of it with page reads and transactions, however many questions they ask
    /// at once. Each call makes a share of its own; of a pool that is a share already, a part inside it.
    #[must_use]
    pub fn with_share(&self, places: usize) -> Self {
        let own = Arc::new(Semaphore::new(places));
        Self {
            shares: std::iter::once(own)
                .chain(self.shares.iter().cloned())
                .collect(),
            ..self.clone()
        }
    }

    /// The same pool, where a page read ends after `limit` at the latest: half of it is for the wait for a place. The connection of a
    /// statement that is cut off is closed, and Postgres stops within the second in which it looks for its client.
    #[must_use]
    pub fn with_limit(&self, limit: Duration) -> Self {
        Self {
            limit: Some(limit),
            ..self.clone()
        }
    }

    /// [`Db::open`], and one connection made at once: a wrong address or login is an error here.
    pub async fn connect(config: &DbConfig) -> Result<Self, DbError> {
        let db = Self::open(config)?;
        db.lease(Bounds::READ).await?.end(End::Clean);
        Ok(db)
    }

    /// Whether the database answers this login now, for a readiness check.
    pub async fn ready(&self) -> Result<(), DbError> {
        sqlx::query_scalar!(r#"SELECT 1 AS "one!""#)
            .fetch_one(self.within(Bounds::PROBE))
            .await?;
        Ok(())
    }

    /// Waits at most `bounds.wait`, for a free place and for a connection to be made or questioned.
    pub(crate) async fn lease(&self, bounds: Bounds) -> Result<Lease, DbError> {
        let place = async {
            // Before a place of all: those who wait here take none from the others.
            // Everybody takes them in the same order, so nobody waits in a circle.
            let mut shares = Vec::new();
            if !bounds.short {
                for share in self.shares.iter() {
                    shares.extend(share.clone().acquire_owned().await.ok());
                }
            }
            let long = if bounds.short {
                None
            } else {
                match self.long.clone().try_acquire_owned() {
                    Ok(place) => Some(place),
                    Err(_) => {
                        let _waits = Queued::new(&self.queued);
                        // Never closed, so never an error.
                        self.long.clone().acquire_owned().await.ok()
                    }
                }
            };
            self.pool.get().await.map(|slot| (slot, (shares, long)))
        };
        match timeout(bounds.wait, place).await {
            Ok(Ok((slot, places))) => Ok(Lease {
                slot: Some(slot),
                places,
                pool: self.pool.clone(),
                dropped: End::Broken,
            }),
            Ok(Err(PoolError::Backend(error))) => Err(error),
            Ok(Err(PoolError::Closed)) => Err(DbError::of(DbErrorKind::Connection)),
            Ok(Err(_)) | Err(_) => Err(DbError::of(DbErrorKind::PoolTimeout)),
        }
    }

    /// The pool's counters now, for the runtime's log line.
    #[must_use]
    pub fn pool_status(&self) -> PoolStatus {
        let status = self.pool.status();
        // Everybody past `long`: with a connection, making one, or waiting for a place. deadpool calls the last two "waiting".
        let users = status.size.saturating_sub(status.available) + status.waiting;
        let busy = users.min(status.max_size);
        PoolStatus {
            total: busy + status.available,
            idle: status.available,
            waiting: users - busy + self.queued.load(Ordering::Relaxed),
        }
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

    /// Starts work that goes on after the answer: a push, a mail, a page refresh. Next calls it `after()`. The service waits for it before
    /// it stops, so nothing outside this function may use `tokio::spawn` for such work.
    ///
    /// `what` names it in the log. `limit`: 15 seconds, unless the call it makes has a longer one of its own. What takes longer is dropped,
    /// and whether it happened is then unknown. Start it from inside [`Db::run_to_end`]: a visitor who leaves would otherwise prevent it.
    pub fn spawn_tracked<F>(&self, what: &'static str, limit: Duration, work: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.tasks.spawn(async move {
            if timeout(limit, work).await.is_err() {
                tracing::warn!(what, ?limit, "work after an answer took too long");
            }
        });
    }

    /// Call when the stop signal comes, before the HTTP server drains: a job asks [`Db::is_stopping`] between two steps and ends there.
    pub fn stop_jobs(&self) {
        self.stopping.cancel();
    }

    /// A long job must end at its next safe point and release its lock.
    #[must_use]
    pub fn is_stopping(&self) -> bool {
        self.stopping.is_cancelled()
    }

    /// Ends when [`Db::stop_jobs`] is called, for a job that sleeps between two steps.
    pub async fn stopping(&self) {
        self.stopping.cancelled().await;
    }

    /// Call after the HTTP server has stopped: waits for work whose visitor has left, then closes the pool.
    /// `false` if `limit` ran out first.
    pub async fn shutdown(&self, limit: Duration) -> bool {
        self.stop_jobs();
        self.tasks.close();
        let finished = timeout(limit, self.tasks.wait()).await.is_ok();
        self.pool.close();
        finished
    }
}

/// `totalCount`, `idleCount` and `waitingCount` of node-postgres.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PoolStatus {
    /// Connections, those being made included.
    pub total: usize,
    pub idle: usize,
    /// Callers without a place.
    pub waiting: usize,
}

/// One caller in the queue, until it is dropped.
struct Queued<'a>(&'a AtomicUsize);

impl<'a> Queued<'a> {
    fn new(queued: &'a AtomicUsize) -> Self {
        queued.fetch_add(1, Ordering::Relaxed);
        Self(queued)
    }
}

impl Drop for Queued<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Until the last clone of the pool is gone.
async fn release_idle(pool: WeakPool<Connector>, limit: Duration) {
    loop {
        tokio::time::sleep(limit.max(Duration::from_secs(1)) / 4).await;
        let Some(pool) = pool.upgrade() else {
            return;
        };
        pool.retain(|slot, _| slot.since.elapsed() < limit);
    }
}

struct Connector {
    options: PgConnectOptions,
    role_check: RoleCheck,
    /// One connection was found dead at this moment: those resting since before are likely dead as well, and asking
    /// them one by one would take a request longer than it has.
    stale: Mutex<Option<Instant>>,
}

impl Connector {
    fn found_dead(&self) {
        *self.stale.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    fn is_stale(&self, since: Instant) -> bool {
        let stale = self.stale.lock().unwrap_or_else(PoisonError::into_inner);
        stale.is_some_and(|dead| since <= dead)
    }
}

pub(crate) struct Slot {
    conn: PgConnection,
    since: Instant,
}

impl Manager for Connector {
    type Type = Slot;
    type Error = DbError;

    async fn create(&self) -> Result<Slot, DbError> {
        let mut conn = PgConnection::connect_with(&self.options).await?;
        if self.role_check == RoleCheck::LeastPrivilege {
            refuse_powerful_role(&mut conn).await?;
        }
        Ok(Slot {
            conn,
            since: Instant::now(),
        })
    }

    /// Before a connection is used again. An error closes it, and the next one is tried or made.
    async fn recycle(&self, slot: &mut Slot, metrics: &Metrics) -> RecycleResult<DbError> {
        if metrics.created.elapsed() > MAX_AGE || self.is_stale(slot.since) {
            return Err(DbError::of(DbErrorKind::Connection).into());
        }
        if slot.since.elapsed() > RESTED {
            let answer = ping(&mut slot.conn, PING_LIMIT).await;
            if answer.is_err() {
                self.found_dead();
            }
            answer?;
        }
        Ok(())
    }
}

async fn ping(conn: &mut PgConnection, limit: Duration) -> Result<(), DbError> {
    match timeout(limit, conn.ping()).await {
        Ok(answer) => Ok(answer?),
        Err(_) => Err(DbError::of(DbErrorKind::Connection)),
    }
}

/// How the work on a connection ended, which decides what happens to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    /// Postgres answered everything and no transaction is open: the next request may have it at once.
    Clean,
    /// The request was dropped in the middle of one statement. It comes back once Postgres has answered that.
    Dropped,
    /// Silent, lost, or inside a transaction: it is closed, which rolls back, and its place is free at once.
    Broken,
}

/// In the caller's shares, and among all page reads.
type Places = (Vec<OwnedSemaphorePermit>, Option<OwnedSemaphorePermit>);

/// One connection, on loan.
pub(crate) struct Lease {
    slot: Option<Object<Connector>>,
    places: Places,
    pool: Pool<Connector>,
    /// What it means if nobody says how the work ended.
    dropped: End,
}

impl Lease {
    pub(crate) fn if_dropped(mut self, end: End) -> Self {
        self.dropped = end;
        self
    }

    /// `None` never happens: the slot leaves only in `give_back`, which takes the lease.
    pub(crate) fn conn(&mut self) -> Result<&mut PgConnection, DbError> {
        match &mut self.slot {
            Some(slot) => Ok(&mut slot.conn),
            None => Err(DbError::of(DbErrorKind::Connection)),
        }
    }

    pub(crate) fn end(mut self, end: End) {
        self.give_back(end);
    }

    fn give_back(&mut self, end: End) {
        let Some(mut slot) = self.slot.take() else {
            return;
        };
        match end {
            End::Clean => slot.since = Instant::now(),
            End::Broken => {
                drop(Object::take(slot));
            }
            End::Dropped => {
                let Ok(runtime) = tokio::runtime::Handle::try_current() else {
                    drop(Object::take(slot));
                    return;
                };
                let places = std::mem::take(&mut self.places);
                runtime.spawn(async move {
                    let _until_settled = places;
                    match ping(&mut slot.conn, SETTLE_LIMIT).await {
                        Ok(()) => slot.since = Instant::now(),
                        Err(_) => drop(Object::take(slot)),
                    }
                });
            }
        }
    }

    /// The connection was found dead.
    pub(crate) fn lost(self) {
        self.pool.manager().found_dead();
        self.end(End::Broken);
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.give_back(self.dropped);
    }
}

/// A wrong secret (the TypeScript app's login) must stop the start, not quietly remove the protection.
async fn refuse_powerful_role(conn: &mut PgConnection) -> Result<(), DbError> {
    let powerful = sqlx::query_scalar!(
        r#"SELECT (rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb OR rolreplication
                   OR EXISTS (SELECT 1 FROM pg_auth_members WHERE member = r.oid)
                   OR EXISTS (SELECT 1 FROM pg_class WHERE relowner = r.oid)) AS "powerful!"
             FROM pg_roles r WHERE rolname = current_user"#
    )
    .fetch_one(conn)
    .await?;
    if powerful {
        return Err(DbError::of(DbErrorKind::RoleTooPowerful));
    }
    Ok(())
}
