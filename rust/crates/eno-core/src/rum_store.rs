//! `src/lib/rum/store.ts`: the page-speed totals on their way to Postgres. A beacon adds to a map in memory, and every 30 seconds one
//! statement adds the whole map to `rum_daily`, so a beacon never waits for the database. A restart loses at most the last 30 seconds.
//!
//! One [`RumStore`] for the process: page-speed, buy and page-visits share its map and its limiter.

use std::collections::HashMap;
use std::fmt;
use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eno_db::{Db, DbError, DbErrorKind, TxOptions};
use indexmap::IndexMap;
use js_compat::date::to_iso_string;
use js_compat::order::compare_utf16;
use js_compat::text::{to_lower_case, trim};
use tokio::time::{Instant, MissedTickBehavior, interval_at};

/// Different rows the map holds. Later new ones are dropped until the next flush; rows it has keep counting.
pub const MAX_PENDING_ROWS: usize = 20_000;

pub const FLUSH_EVERY: Duration = Duration::from_secs(30);

/// About 13 months, as /privacy says.
pub const RETENTION_DAYS: i64 = 400;

/// At this many senders the limiter starts again: a fresh minute for everyone is better than memory without a bound.
pub const MAX_LIMITER_KEYS: usize = 50_000;

const LIMITER_WINDOW_MS: i64 = 60_000;
const NO_TABLE_LOG_EVERY_MS: i64 = 600_000;
const VN_OFFSET_MS: i64 = 7 * 3_600_000;
const DAY_MS: i64 = 86_400_000;

/// Postgres ends the statement at 30 seconds in the TypeScript app too. Nobody waits for a flush, so it may wait for a connection.
const WRITE: TxOptions = TxOptions {
    isolation: eno_db::Isolation::ReadCommitted,
    limit: Duration::from_secs(30),
    wait: Duration::from_secs(10),
    idle: None,
};

/// Rows above zero are added. Rows below zero (a measurement that moved to another bucket) only lower
/// a row that exists, never below zero.
const ADD: &str = "
    with t as (
      select * from unnest($1::text[]::date[], $2::text[], $3::text[], $4::text[], $5::int[], $6::bigint[])
        as t(day, edition, family, dims, bucket, n)
    ), up as (
      insert into rum_daily (day, edition, family, dims, bucket, n)
      select day, edition, family, dims, bucket, n from t where n > 0
      on conflict (day, edition, family, dims, bucket) do update set n = rum_daily.n + excluded.n
    )
    update rum_daily r set n = greatest(0, r.n + t.n)
      from t
     where t.n < 0 and r.day = t.day and r.edition = t.edition and r.family = t.family and r.dims = t.dims and r.bucket = t.bucket";

/// `delta` more on one row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RumOp {
    pub family: String,
    pub dims: String,
    pub bucket: i32,
    pub delta: i64,
    /// The day the first beacon was counted on, where a measurement moves. `None`: the day it arrives.
    pub day: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flushed {
    pub rows: usize,
    /// Changes that found the map full since the flush before.
    pub dropped: u64,
}

struct Row {
    day: String,
    edition: String,
    family: String,
    dims: String,
    bucket: i32,
    n: i64,
}

/// By [`row_id`], in the order of arrival: which rows fit after a failed write depends on it.
type Pending = IndexMap<String, Row>;

struct Hits {
    n: u32,
    until: i64,
}

#[derive(Default)]
struct State {
    pending: Pending,
    dropped: u64,
    timer: bool,
    flushing: bool,
    /// Days since 1970 in Vietnam.
    last_prune_day: Option<i64>,
    no_table_logged_at: Option<i64>,
    limiter: HashMap<String, Hits>,
}

struct Inner {
    db: Db,
    state: Mutex<State>,
}

impl Inner {
    /// Never held across an `await`.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Clone)]
pub struct RumStore(Arc<Inner>);

/// Shows no address of the limiter.
impl fmt::Debug for RumStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RumStore")
    }
}

/// While one lives, other flushes are refused. Also gone when the flush is dropped half way.
struct Flushing<'a>(&'a Inner);

impl Drop for Flushing<'_> {
    fn drop(&mut self) {
        self.0.state().flushing = false;
    }
}

impl RumStore {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self(Arc::new(Inner {
            db,
            state: Mutex::default(),
        }))
    }

    /// The abuse limit: at most `per_minute` calls for one key in a minute that begins with its first call. The first call always passes,
    /// and refused calls count. The key is an address, held until its minute is over and the next flush forgets it, and written nowhere.
    #[must_use]
    pub fn allow_beacon(&self, key: &str, per_minute: u32, now_ms: i64) -> bool {
        let mut state = self.0.state();
        if let Some(hits) = state.limiter.get_mut(key)
            && hits.until > now_ms
        {
            hits.n = hits.n.saturating_add(1);
            return hits.n <= per_minute;
        }
        if state.limiter.len() >= MAX_LIMITER_KEYS {
            state.limiter.clear();
        }
        let until = now_ms.saturating_add(LIMITER_WINDOW_MS);
        state.limiter.insert(key.to_owned(), Hits { n: 1, until });
        true
    }

    /// Adds the changes of one beacon to the map. The first call starts the timer.
    pub fn record(&self, day: &str, edition: &str, ops: &[RumOp]) {
        let mut state = self.0.state();
        for op in ops {
            let day = op.day.as_deref().unwrap_or(day);
            let id = row_id(day, edition, op);
            if let Some(row) = state.pending.get_mut(&id) {
                row.n = row.n.saturating_add(op.delta);
            } else if state.pending.len() >= MAX_PENDING_ROWS {
                state.dropped += 1;
            } else {
                let row = Row {
                    day: day.to_owned(),
                    edition: edition.to_owned(),
                    family: op.family.clone(),
                    dims: op.dims.clone(),
                    bucket: op.bucket,
                    n: op.delta,
                };
                state.pending.insert(id, row);
            }
        }
        if !state.timer
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            state.timer = true;
            runtime.spawn(flush_on_time(self.clone()));
        }
    }

    /// Writes the map in one statement and empties it. `None` when another flush is still writing or when the write failed.
    ///
    /// A failed write puts its rows back, except when the table is missing (its DDL runs before the deploy) and when nobody knows whether
    /// the write was saved: too few is better than counted twice. Do not drop the future half way: the rows it took would be lost.
    pub async fn flush(&self, now_ms: i64) -> Option<Flushed> {
        let (batch, dropped) = {
            let mut state = self.0.state();
            state.limiter.retain(|_, hits| hits.until > now_ms);
            if state.flushing {
                return None;
            }
            state.flushing = true;
            (mem::take(&mut state.pending), mem::take(&mut state.dropped))
        };
        let _flushing = Flushing(&self.0);
        let columns = Columns::of(&batch);
        let rows = columns.n.len();
        if rows > 0
            && let Err(error) = add(&self.0.db, columns).await
        {
            self.not_written(batch, dropped, &error, now_ms);
            return None;
        }
        if dropped > 0 {
            tracing::error!(
                op = "rum.flush",
                "page-speed: {dropped} ops dropped — the pending map was full ({MAX_PENDING_ROWS} rows)"
            );
        }
        self.prune(now_ms).await;
        Some(Flushed { rows, dropped })
    }

    fn not_written(&self, batch: Pending, dropped: u64, error: &DbError, now_ms: i64) {
        let mut state = self.0.state();
        state.dropped += dropped;
        // A missing column counts as well: the table is not the one this code was written for.
        if matches!(error.sqlstate().as_deref(), Some("42P01" | "42703")) {
            // Again every ten minutes: a deploy that ran before its DDL must not look healthy for days.
            let due = state
                .no_table_logged_at
                .is_none_or(|at| now_ms.saturating_sub(at) >= NO_TABLE_LOG_EVERY_MS);
            if due {
                state.no_table_logged_at = Some(now_ms);
                tracing::error!(%error, op = "rum.flush.no-table", "page-speed: the totals have no table");
            }
            return;
        }
        if error.kind() == DbErrorKind::CommitUnknown {
            tracing::error!(%error, op = "rum.flush", rows = batch.len(), "page-speed: totals dropped, they may be saved or not");
            return;
        }
        for (id, row) in batch {
            if let Some(newer) = state.pending.get_mut(&id) {
                newer.n = newer.n.saturating_add(row.n);
            } else if state.pending.len() < MAX_PENDING_ROWS {
                state.pending.insert(id, row);
            } else {
                state.dropped += 1;
            }
        }
        tracing::error!(%error, op = "rum.flush", "page-speed: the totals were not written");
    }

    /// Once in a Vietnamese day, and not again that day if it fails.
    async fn prune(&self, now_ms: i64) {
        let today = now_ms.saturating_add(VN_OFFSET_MS).div_euclid(DAY_MS);
        if self.0.state().last_prune_day.replace(today) == Some(today) {
            return;
        }
        let Some(cutoff) = iso_day(today - RETENTION_DAYS) else {
            return;
        };
        let deleted = sqlx::query("delete from rum_daily where day < $1::text::date")
            .bind(cutoff)
            .execute(self.0.db.one_write())
            .await;
        if let Err(error) = deleted.map_err(DbError::from)
            && error.sqlstate().as_deref() != Some("42P01")
        {
            tracing::error!(%error, op = "rum.prune", "page-speed: old totals were not deleted");
        }
    }
}

/// `setInterval`: a tick comes while a slow flush still writes, and only makes the limiter forget. Ends when the service stops.
async fn flush_on_time(store: RumStore) {
    let mut ticks = interval_at(Instant::now() + FLUSH_EVERY, FLUSH_EVERY);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            () = store.0.db.stopping() => return,
            _ = ticks.tick() => {
                let store = store.clone();
                tokio::spawn(async move { store.flush(now_ms()).await });
            }
        }
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .unwrap_or(0)
}

/// `YYYY-MM-DD` of a number of days since 1970.
fn iso_day(days: i64) -> Option<String> {
    let mut day = to_iso_string(days.saturating_mul(DAY_MS) as f64)?;
    day.truncate(10);
    Some(day)
}

fn row_id(day: &str, edition: &str, op: &RumOp) -> String {
    format!(
        "{day}\u{1}{edition}\u{1}{}\u{1}{}\u{1}{}",
        op.family, op.dims, op.bucket
    )
}

/// What [`ADD`] binds. In key order, so that two processes do not wait for each other's inserts; without the rows that came to zero.
#[derive(Default)]
struct Columns {
    day: Vec<String>,
    edition: Vec<String>,
    family: Vec<String>,
    dims: Vec<String>,
    bucket: Vec<i32>,
    n: Vec<i64>,
}

impl Columns {
    fn of(batch: &Pending) -> Self {
        let mut rows: Vec<_> = batch.iter().filter(|(_, row)| row.n != 0).collect();
        rows.sort_by(|(a, _), (b, _)| compare_utf16(a, b));
        let mut columns = Self::default();
        for (_, row) in rows {
            columns.day.push(row.day.clone());
            columns.edition.push(row.edition.clone());
            columns.family.push(row.family.clone());
            columns.dims.push(row.dims.clone());
            columns.bucket.push(row.bucket);
            columns.n.push(row.n);
        }
        columns
    }
}

/// In a transaction, though it is one statement: only then does a lost connection say whether the write can have been saved.
async fn add(db: &Db, rows: Columns) -> Result<(), DbError> {
    db.transaction_with(WRITE, move |tx| {
        Box::pin(async move {
            sqlx::query(ADD)
                .bind(rows.day)
                .bind(rows.edition)
                .bind(rows.family)
                .bind(rows.dims)
                .bind(rows.bucket)
                .bind(rows.n)
                // Read again each time, as node-postgres does: a missing column is then found before a value that Postgres refuses.
                .persistent(false)
                .execute(&mut **tx)
                .await?;
            Ok(())
        })
    })
    .await
}

/// Who one sender is: an IPv4 address as it is, an IPv6 address by its /64, which one subscriber can walk through freely, and an IPv4
/// address written as IPv6 as IPv4. Anything else as it is, in small letters.
///
/// Not `eno_guard`'s key for an address: that one writes some addresses differently.
#[must_use]
pub fn limiter_key(ip: &str) -> String {
    let address = to_lower_case(trim(ip));
    if !address.contains(':') {
        return address;
    }
    if let Some(v4) = address.strip_prefix("::ffff:").filter(|v4| is_dotted(v4)) {
        return v4.to_owned();
    }
    let split = |part: &str| -> Vec<String> {
        if part.is_empty() {
            Vec::new()
        } else {
            part.split(':').map(str::to_owned).collect()
        }
    };
    // What follows a second `::` is dropped.
    let mut parts = address.split("::");
    let mut groups = split(parts.next().unwrap_or_default());
    if let Some(tail) = parts.next() {
        let tail = split(tail);
        let zeros = 8_usize.saturating_sub(groups.len() + tail.len());
        groups.extend(std::iter::repeat_n("0".to_owned(), zeros));
        groups.extend(tail);
    }
    let Some(network) = groups.get(..4) else {
        return address;
    };
    let network: Vec<&str> = network.iter().map(|group| short_group(group)).collect();
    format!("{}::/64", network.join(":"))
}

/// Four groups of one to three digits.
fn is_dotted(text: &str) -> bool {
    text.split('.').count() == 4
        && text
            .split('.')
            .all(|part| (1..=3).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))
}

/// `replace(/^0+(?=.)/, '')`: one zero stays where nothing follows, and a line break is nothing to `.`.
fn short_group(group: &str) -> &str {
    let rest = group.trim_start_matches('0');
    if rest.is_empty() || rest.starts_with(['\n', '\r', '\u{2028}', '\u{2029}']) {
        let zeros = group.len() - rest.len();
        return &group[zeros.saturating_sub(1)..];
    }
    rest
}

#[cfg(test)]
#[path = "rum_store_tests.rs"]
mod tests;
