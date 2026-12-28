//! `src/lib/page-visits/store.ts`; unit `area:page-visits#1`, note `area-page-visits-1.md`.
//!
//! Visits wait in memory and go to Postgres in one statement every 30 seconds: opening a page never waits for the database. A restart
//! loses at most the last half minute.
//!
//! ⛔ Nothing about a visitor is stored: the row is a page and a number. To count somebody who reloads once, a digest of address, browser
//! family and page is held in memory for half an hour, under a key made at start and kept nowhere.
//!
//! `visitsTo` has no caller outside tests and is not ported (decision 2 of the questions).

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use eno_base::log::{ErrorInfo, log_error};
use eno_db::{Db, DbError};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tokio::time::{Instant, MissedTickBehavior, interval_at};

use crate::site_stats_shared::coarse_user_agent;

const FLUSH_EVERY: Duration = Duration::from_secs(30);
const SAME_VISIT_MS: i64 = 30 * 60_000;
/// Pages waiting to be written.
const MAX_PENDING: usize = 2_000;
const MAX_SEEN: usize = 50_000;
/// Past this many pages no new one gets a row; those that have one go on counting.
pub const MAX_PAGES: i64 = 100_000;
const MAKE_ROOM: i64 = 20_000;
const MAKE_ROOM_EVERY_MS: i64 = 6 * 3_600_000;
/// As /privacy says: a page nobody has opened for this long loses its row.
pub const RETENTION_DAYS: i32 = 400;
const RETENTION_EVERY_MS: i64 = 86_400_000;
const LOG_EVERY_MS: i64 = 10 * 60_000;

/// Vietnam's day, in address order (two processes writing at a deploy never lock each other out).
const ADD: &str = "
    insert into page_visits (page, n, first_day, last_day)
    select page, n, d, d
      from unnest($1::text[], $2::bigint[]) as t(page, n),
           (select (now() at time zone 'Asia/Ho_Chi_Minh')::date as d) as today
     where (select reltuples from pg_class where oid = 'public.page_visits'::regclass) < $3::bigint
        or exists (select 1 from page_visits v where v.page = t.page)
    on conflict (page) do update set n = page_visits.n + excluded.n, last_day = excluded.last_day";

/// The least opened rows go, never one opened today. TypeScript does not say which of equal rows: here the lowest address first.
const MAKE_ROOM_SQL: &str = "
    delete from page_visits where page in (
      select page from page_visits where last_day < (now() at time zone 'Asia/Ho_Chi_Minh')::date order by n, last_day, page limit $1::bigint)";

const FORGET: &str = "delete from page_visits where last_day < (now() at time zone 'Asia/Ho_Chi_Minh')::date - $1::int";

/// `logError`; a test puts its own in its place.
#[derive(Clone, Copy)]
pub(crate) struct Ports {
    pub log: fn(ErrorInfo, Map<String, Value>),
}

const PORTS: Ports = Ports { log: log_error };

#[derive(Default)]
struct State {
    /// By page, in byte order: the order of the write.
    pending: BTreeMap<String, i64>,
    /// Digest to the end of its half hour.
    seen: HashMap<[u8; 32], i64>,
    timer: bool,
    flushing: bool,
    logged: HashMap<&'static str, i64>,
    room_at: i64,
    kept_at: i64,
}

struct Inner {
    db: Db,
    key: [u8; 32],
    ports: Ports,
    state: Mutex<State>,
}

impl Inner {
    /// Never held across an `await`.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One for the process.
#[derive(Clone)]
pub struct PageVisits(Arc<Inner>);

/// Shows nothing of a visitor, and not the key.
impl fmt::Debug for PageVisits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PageVisits")
    }
}

/// While one lives, other flushes are refused. Also gone when the flush is dropped half way.
struct Flushing<'a>(&'a Inner);

impl Drop for Flushing<'_> {
    fn drop(&mut self) {
        self.0.state().flushing = false;
    }
}

impl PageVisits {
    /// Fails only when the system has no random bytes for the key.
    pub fn new(db: Db) -> Result<Self, getrandom::Error> {
        Self::with(db, PORTS)
    }

    pub(crate) fn with(db: Db, ports: Ports) -> Result<Self, getrandom::Error> {
        let mut key = [0; 32];
        getrandom::fill(&mut key)?;
        Ok(Self(Arc::new(Inner {
            db,
            key,
            ports,
            state: Mutex::default(),
        })))
    }

    /// Counts this visit unless the same browser opened the same page in the last half hour. True when it counted. The first counted
    /// visit starts the timer.
    pub fn record_visit(&self, page: &str, ip: &str, ua: &str, now_ms: i64) -> bool {
        let coarse = coarse_user_agent(ua);
        let id: [u8; 32] = Sha256::new()
            .chain_update(self.0.key)
            .chain_update(format!("{ip} {coarse} {page}"))
            .finalize()
            .into();
        let mut state = self.0.state();
        if state.seen.get(&id).is_some_and(|until| *until > now_ms) {
            return false;
        }
        if state.seen.len() >= MAX_SEEN {
            state.seen.retain(|_, until| *until > now_ms);
        }
        // Full of fresh visits: this one is not counted.
        if state.seen.len() >= MAX_SEEN {
            return false;
        }
        if !state.pending.contains_key(page) && state.pending.len() >= MAX_PENDING {
            return false;
        }
        state.seen.insert(id, now_ms.saturating_add(SAME_VISIT_MS));
        *state.pending.entry(page.to_owned()).or_default() += 1;
        if !state.timer
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            state.timer = true;
            runtime.spawn(flush_on_time(self.clone()));
        }
        true
    }

    /// Writes what waits in one statement. Returns the rows written: 0 also when nothing waits, another flush still writes or the write
    /// failed. Do not drop the future half way: the visits it took would be lost.
    pub async fn flush(&self, now_ms: i64) -> u64 {
        let batch = {
            let mut state = self.0.state();
            state.seen.retain(|_, until| *until > now_ms);
            if state.flushing || state.pending.is_empty() {
                return 0;
            }
            state.flushing = true;
            std::mem::take(&mut state.pending)
        };
        let _flushing = Flushing(&self.0);
        let rows = batch.len() as u64;
        let pages: Vec<String> = batch.keys().cloned().collect();
        let counts: Vec<i64> = batch.values().copied().collect();
        let added = sqlx::query(ADD)
            .bind(pages)
            .bind(counts)
            .bind(MAX_PAGES)
            .execute(self.0.db.one_write())
            .await;
        let written = match added {
            Ok(done) => done.rows_affected(),
            Err(error) => {
                let error = DbError::from(error);
                // No table yet: these visits are lost, as the DDL's header says. Any other failure puts them back.
                if error.sqlstate().as_deref() != Some("42P01") {
                    let mut state = self.0.state();
                    for (page, n) in batch {
                        *state.pending.entry(page).or_default() += n;
                    }
                }
                self.note(error.to_string(), "page-visits.flush");
                return 0;
            }
        };
        // What follows never fails the flush: the batch is written, and adding it back would count it twice.
        if written < rows {
            let message = format!(
                "page_visits is full: {} new pages got no row",
                rows - written
            );
            self.note(message, "page-visits.full");
            let due = {
                let mut state = self.0.state();
                let due = now_ms.saturating_sub(state.room_at) > MAKE_ROOM_EVERY_MS;
                if due {
                    state.room_at = now_ms;
                }
                due
            };
            if due {
                let made = sqlx::query(MAKE_ROOM_SQL)
                    .bind(MAKE_ROOM)
                    .execute(self.0.db.one_write())
                    .await;
                if let Err(error) = made {
                    self.note(DbError::from(error).to_string(), "page-visits.make-room");
                }
            }
        }
        let due = {
            let mut state = self.0.state();
            let due = now_ms.saturating_sub(state.kept_at) > RETENTION_EVERY_MS;
            if due {
                state.kept_at = now_ms;
            }
            due
        };
        if due {
            let forgot = sqlx::query(FORGET)
                .bind(RETENTION_DAYS)
                .execute(self.0.db.one_write())
                .await;
            if let Err(error) = forgot {
                self.note(DbError::from(error).to_string(), "page-visits.retention");
            }
        }
        written
    }

    /// Each kind every 10 minutes at most: the counter sits on every page, and a missing table must not fill the log.
    fn note(&self, message: String, op: &'static str) {
        let now = now_ms();
        {
            let mut state = self.0.state();
            let last = state.logged.get(op).copied().unwrap_or(0);
            if now.saturating_sub(last) < LOG_EVERY_MS {
                return;
            }
            state.logged.insert(op, now);
        }
        let error = ErrorInfo {
            name: None,
            message,
            stack: None,
        };
        let context = Map::from_iter([("op".to_owned(), Value::from(op))]);
        (self.0.ports.log)(error, context);
    }
}

/// `setInterval`. A tick that comes while a slow flush still writes only forgets old digests. Ends when the service stops.
async fn flush_on_time(visits: PageVisits) {
    let mut ticks = interval_at(Instant::now() + FLUSH_EVERY, FLUSH_EVERY);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            () = visits.0.db.stopping() => return,
            _ = ticks.tick() => {
                let visits = visits.clone();
                tokio::spawn(async move { visits.flush(now_ms()).await });
            }
        }
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "page_visits_store_tests.rs"]
mod tests;
