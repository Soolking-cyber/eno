//! `src/lib/runtime-stats.ts`; unit `gap-lib#3`, note `gap-lib-3.md`.
//!
//! One line in the container's log every ten minutes: how late timers fired, how busy the workers were, the memory and the pool. The fields
//! are those of the TypeScript's `[eno-runtime]` line, which stays with Next. The measures behind `lag…` and `elu` are not, so the name of the
//! line differs and nobody compares the two.
//!   `lagP50`, `lagP99`, `lagMax`: how late a 20 ms sleep woke, in ms. One blocked worker of several hardly shows. An idle server says 1 to 2:
//!     tokio's clock has steps of 1 ms.
//!   `elu`: the busy part of all workers' time, 0 to 1.
//!   `heapMB`: always null.
//!   `pool`: now, and since the last line the most connections in use, the longest queue, and the share of samples in which anybody waited.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::{Db, PoolStatus};
use js_compat::{json::stringify, number::round, text::is_space};
use serde::Serialize;
use std::{
    io::Write,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tokio::runtime::Handle;

const EVERY: Duration = Duration::from_secs(600);
const POOL_SAMPLE: Duration = Duration::from_millis(250);
const RESOLUTION: Duration = Duration::from_millis(20);
const RESOLUTION_MS: f64 = 20.0;

/// Milliseconds beyond the timer's own 20, from the nanoseconds between two ticks.
#[must_use]
pub fn lag_ms(ns: f64) -> f64 {
    (round((ns / 1e6 - RESOLUTION_MS) * 10.0) / 10.0).max(0.0)
}

/// `vmRssMB`: the resident memory in MB from the text of `/proc/self/status`.
#[must_use]
pub fn vm_rss_mb(status: &str) -> Option<u64> {
    let after_line_ends = status
        .match_indices(['\n', '\r', '\u{2028}', '\u{2029}'])
        .filter_map(|(at, end)| status.get(at + end.len()..));
    let kb = std::iter::once(status)
        .chain(after_line_ends)
        .find_map(resident_kb)?;
    // Half a megabyte goes up.
    Some(kb.saturating_add(512) / 1024)
}

/// The number in `VmRSS:   314572 kB`, if the text begins with it.
fn resident_kb(text: &str) -> Option<u64> {
    let text = text.strip_prefix("VmRSS:")?;
    let number = text.trim_start_matches(is_space);
    let after = number.trim_start_matches(|c: char| c.is_ascii_digit());
    let unit = after.trim_start_matches(is_space);
    let spaced = number.len() < text.len() && unit.len() < after.len();
    let digits = number.get(..number.len() - after.len())?;
    let kilobytes = spaced && unit.starts_with("kB");
    kilobytes.then(|| digits.parse().ok())?
}

fn rss_mb() -> Option<u64> {
    vm_rss_mb(&std::fs::read_to_string("/proc/self/status").ok()?)
}

/// Nanoseconds between two ticks.
#[derive(Clone, Copy, Debug, Default)]
struct Ticks {
    p50: u64,
    p99: u64,
    max: u64,
}

impl Ticks {
    /// Leaves `ticks` empty. The value at a rank, as Node's histogram, which keeps three digits of it.
    fn take(ticks: &mut Vec<u64>) -> Self {
        ticks.sort_unstable();
        let at = |percent: usize| {
            let rank = (ticks.len() * percent + 50) / 100;
            ticks.get(rank.max(1) - 1).copied().unwrap_or(0)
        };
        let taken = Self {
            p50: at(50),
            p99: at(99),
            max: ticks.last().copied().unwrap_or(0),
        };
        ticks.clear();
        taken
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    lag_p50: f64,
    lag_p99: f64,
    lag_max: f64,
    elu: Option<f64>,
    #[serde(rename = "rssMB")]
    rss_mb: Option<u64>,
    #[serde(rename = "heapMB")]
    heap_mb: Option<u64>,
    pool: Pool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Pool {
    total: usize,
    idle: usize,
    busy_max: usize,
    waiting_max: usize,
    waiting_pct: f64,
}

/// What was seen of the pool since the last line.
#[derive(Clone, Copy, Debug, Default)]
struct Window {
    samples: u32,
    waiting: u32,
    waiting_max: usize,
    busy_max: usize,
}

impl Window {
    fn sample(&mut self, pool: PoolStatus) {
        self.samples += 1;
        self.waiting += u32::from(pool.waiting > 0);
        self.waiting_max = self.waiting_max.max(pool.waiting);
        self.busy_max = self.busy_max.max(pool.total.saturating_sub(pool.idle));
    }

    /// The object of the line; the next window begins.
    fn line(
        &mut self,
        ticks: Ticks,
        elu: Option<f64>,
        rss_mb: Option<u64>,
        pool: PoolStatus,
    ) -> serde_json::Result<String> {
        let seen = std::mem::take(self);
        let lag = |ns: u64| lag_ms(ns as f64);
        let waiting_pct = if seen.samples == 0 {
            0.0
        } else {
            round(1000.0 * f64::from(seen.waiting) / f64::from(seen.samples)) / 10.0
        };
        stringify(&Line {
            lag_p50: lag(ticks.p50),
            lag_p99: lag(ticks.p99),
            lag_max: lag(ticks.max),
            elu,
            rss_mb,
            heap_mb: None,
            pool: Pool {
                total: pool.total,
                idle: pool.idle,
                busy_max: seen.busy_max,
                waiting_max: seen.waiting_max,
                waiting_pct,
            },
        })
    }
}

/// The time all workers were busy, since the start, and their number.
#[cfg(target_has_atomic = "64")]
fn busy() -> Option<(Duration, usize)> {
    let metrics = Handle::try_current().ok()?.metrics();
    let workers = metrics.num_workers();
    let of = |worker| metrics.worker_total_busy_duration(worker);
    Some(((0..workers).map(of).sum(), workers))
}

#[cfg(not(target_has_atomic = "64"))]
fn busy() -> Option<(Duration, usize)> {
    None
}

/// The share of `window` that was busy, to three digits.
fn utilization(busy: Duration, workers: usize, window: Duration) -> Option<f64> {
    let all = window.as_secs_f64() * workers as f64;
    (all > 0.0).then(|| round((busy.as_secs_f64() / all).min(1.0) * 1000.0) / 1000.0)
}

/// `startRuntimeStats`, for the start of the server. Only the first call of a process starts anything; the task of a later one ends at once.
/// It ends when the server stops.
pub fn start_runtime_stats(db: Db) -> tokio::task::JoinHandle<()> {
    static STARTED: AtomicBool = AtomicBool::new(false);
    let first = !STARTED.swap(true, Ordering::Relaxed);
    tokio::spawn(async move {
        if first {
            watch(db, EVERY, |line| {
                // Whole and at once. A closed stream loses the line and nothing else.
                let _ = writeln!(std::io::stdout().lock(), "[eno-rust-runtime] {line}");
            })
            .await;
        }
    })
}

async fn watch(db: Db, every: Duration, print: impl Fn(&str)) {
    let mut window = Window::default();
    let mut ticks = Vec::new();
    let mut busy_before = busy();
    let mut window_start = Instant::now();
    let mut next_sample = window_start + POOL_SAMPLE;
    while !db.is_stopping() {
        let slept = Instant::now();
        tokio::time::sleep(RESOLUTION).await;
        let now = Instant::now();
        ticks.push(u64::try_from((now - slept).as_nanos()).unwrap_or(u64::MAX));
        if now >= next_sample {
            window.sample(db.pool_status());
            // On time on average; after a long stall one sample, not all those that were missed.
            next_sample = (next_sample + POOL_SAMPLE).max(now);
        }
        let length = now - window_start;
        if length >= every {
            let busy_now = busy();
            let elu = busy_before
                .zip(busy_now)
                .and_then(|((before, _), (after, workers))| {
                    utilization(after.saturating_sub(before), workers, length)
                });
            (busy_before, window_start) = (busy_now, now);
            match window.line(Ticks::take(&mut ticks), elu, rss_mb(), db.pool_status()) {
                Ok(line) => print(&line),
                Err(error) => tracing::warn!(%error, "the runtime's line"),
            }
        }
    }
}

#[cfg(test)]
#[path = "runtime_stats_tests.rs"]
mod tests;
