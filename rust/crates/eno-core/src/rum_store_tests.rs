#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Read as _;
use std::time::Duration;

use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{Connection, Executor, PgConnection};
use tracing::field::{Field, Visit};
use tracing::span;

use super::*;

const NOW: i64 = 1_792_126_800_000; // 2026-10-16T05:00:00Z

fn op(family: &str, dims: &str, bucket: i32, delta: i64) -> RumOp {
    RumOp {
        family: family.to_owned(),
        dims: dims.to_owned(),
        bucket,
        delta,
        day: None,
    }
}

fn numbered(from: usize, count: usize) -> Vec<RumOp> {
    (from..from + count)
        .map(|i| op("ttfb", &format!("home|{i}"), 100, 1))
        .collect()
}

/// `ENO_RUM_FULL` names a folder with the whole recordings, unpacked.
fn recorded(name: &str, fixture: &str) -> String {
    let Ok(folder) = std::env::var("ENO_RUM_FULL") else {
        return fixture.to_owned();
    };
    let mut text = String::new();
    let mut file = std::fs::File::open(format!("{folder}/{name}")).unwrap();
    file.read_to_string(&mut text).unwrap();
    text
}

/// `oracle/keys.test.ts` asked `limiterKey`.
#[test]
fn a_sender_has_the_key_of_the_typescript_function() {
    let lines = recorded(
        "keys.jsonl",
        include_str!("../tests/fixtures/shared-lib_rum-1-keys.jsonl"),
    );
    let mut count = 0;
    for line in lines.split_terminator('\n') {
        let (input, key): (String, String) = serde_json::from_str(line).unwrap();
        assert_eq!(limiter_key(&input), key, "{input:?}");
        count += 1;
    }
    assert!(count > 700);
    println!("{count} addresses compared");
}

/// The `op` of every error logged on this thread.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    fn take(&self) -> Vec<String> {
        mem::take(&mut self.0.lock().unwrap())
    }
}

impl Visit for Log {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "op" {
            self.0.lock().unwrap().push(value.to_owned());
        }
    }
    fn record_debug(&mut self, _: &Field, _: &dyn fmt::Debug) {}
}

impl tracing::Subscriber for Log {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target().starts_with("eno_core::rum_store")
    }
    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }
    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        event.record(&mut self.clone());
    }
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

/// The database of this unit, and a login that may change its tables. The tests take turns on it.
async fn throwaway() -> (Db, PgConnection) {
    let url = std::env::var("ENO_CORE_TEST_DB").expect("ENO_CORE_TEST_DB");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    // Held until the test's connection closes.
    admin.execute("select pg_advisory_lock(726)").await.unwrap();
    // A run that failed may have left the table broken. The columns and the key of scripts/rum-ddl.mjs.
    sqlx::raw_sql(
        "drop table if exists rum_daily, rum_daily_away;
         drop function if exists rum_no(), rum_end();
         create table rum_daily (day date not null, edition text not null, family text not null, dims text not null,
             bucket integer not null, n bigint not null default 0, primary key (day, edition, family, dims, bucket))",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    (Db::open(&config).unwrap(), admin)
}

/// Without the timer, which would flush between two steps.
fn quiet(db: &Db) -> RumStore {
    let store = RumStore::new(db.clone());
    store.0.state().timer = true;
    store
}

fn crowd(store: &RumStore, count: usize, now: i64) {
    for i in 0..count {
        let _ = store.allow_beacon(&format!("k{i}"), 5, now);
    }
}

async fn text(admin: &mut PgConnection, sql: &'static str) -> Option<String> {
    sqlx::query_scalar(sql).fetch_one(admin).await.ok()
}

/// As in `oracle/store.test.ts`.
const TABLE: &str = r#"select count(*)::text || ' ' || coalesce(sum(n), 0)::text || ' ' || coalesce(md5(string_agg(concat_ws('|', day, edition, family, dims, bucket, n), E'\n' order by day, edition collate "C", family collate "C", dims collate "C", bucket)), '') from rum_daily"#;
const ORDER: &str = "select coalesce(json_agg(json_build_array(day, family, dims, bucket, n) order by ctid)::text, '[]') from rum_daily";
const SUM: &str = "select count(*)::text || ' ' || coalesce(sum(n), 0)::text from rum_daily";

#[derive(Deserialize)]
struct RecordedOp {
    family: String,
    dims: String,
    bucket: i32,
    delta: i64,
    day: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
enum Step {
    Sql {
        text: String,
    },
    Record {
        day: String,
        edition: String,
        ops: Vec<RecordedOp>,
    },
    Fill {
        from: usize,
        count: usize,
    },
    Flush {
        now: i64,
        out: Option<Value>,
        logs: Vec<String>,
        table: Option<String>,
    },
    Order {
        out: String,
    },
    Allow {
        key: String,
        per: u32,
        now: i64,
        out: bool,
    },
    Crowd {
        count: usize,
        now: i64,
    },
    Reset,
}

/// `oracle/store.test.ts` ran the same steps with `store.ts` and Prisma on the same database: broken tables, refused writes, a full map.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_the_typescript_store_counts_logs_and_writes() {
    let (db, mut admin) = throwaway().await;
    let log = Log::default();
    let _logging = tracing::subscriber::set_default(log.clone());
    let lines = recorded(
        "store.jsonl",
        include_str!("../tests/fixtures/shared-lib_rum-1-store.jsonl"),
    );
    let mut store = quiet(&db);
    let mut flushes = 0;
    for (number, line) in lines.split_terminator('\n').enumerate() {
        let at = number + 1;
        match serde_json::from_str(line).unwrap() {
            Step::Sql { text } => {
                sqlx::raw_sql(sqlx::AssertSqlSafe(text))
                    .execute(&mut admin)
                    .await
                    .unwrap();
            }
            Step::Record { day, edition, ops } => {
                let ops: Vec<_> = ops
                    .into_iter()
                    .map(|op| RumOp {
                        family: op.family,
                        dims: op.dims,
                        bucket: op.bucket,
                        delta: op.delta,
                        day: op.day,
                    })
                    .collect();
                store.record(&day, &edition, &ops);
            }
            Step::Fill { from, count } => {
                store.record("2026-10-16", "marketplace", &numbered(from, count));
            }
            Step::Flush {
                now,
                out,
                logs,
                table,
            } => {
                let answer = store.flush(now).await;
                let answer = answer
                    .map(|done| serde_json::json!({ "rows": done.rows, "dropped": done.dropped }));
                assert_eq!(answer, out, "line {at}");
                assert_eq!(log.take(), logs, "line {at}");
                assert_eq!(text(&mut admin, TABLE).await, table, "line {at}");
                flushes += 1;
            }
            Step::Order { out } => {
                assert_eq!(text(&mut admin, ORDER).await, Some(out), "line {at}");
            }
            Step::Allow { key, per, now, out } => {
                assert_eq!(store.allow_beacon(&key, per, now), out, "line {at}");
            }
            Step::Crowd { count, now } => crowd(&store, count, now),
            Step::Reset => store = quiet(&db),
        }
    }
    assert!(flushes > 100);
    println!("{} steps, {flushes} flushes", lines.lines().count());
}

/// The calls of the same recording that need no database.
#[tokio::test]
async fn the_limiter_answers_as_in_typescript() {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:1/none").unwrap();
    let db = Db::open(&config).unwrap();
    let mut store = quiet(&db);
    let mut crowds = 0;
    let lines = include_str!("../tests/fixtures/shared-lib_rum-1-store.jsonl");
    for (number, line) in lines.split_terminator('\n').enumerate() {
        match serde_json::from_str(line).unwrap() {
            Step::Allow { key, per, now, out } => {
                let at = number + 1;
                assert_eq!(store.allow_beacon(&key, per, now), out, "line {at}");
            }
            Step::Crowd { count, now } => {
                crowd(&store, count, now);
                crowds += 1;
            }
            Step::Reset => store = quiet(&db),
            _ => {}
        }
    }
    assert_eq!(crowds, 1);
}

/// The cases of `store.test.ts` where something happens while a write is on its way.
/// `oracle/inflight.test.ts` plays this, the timer and the missing server with `store.ts`: the same, but it counts the row of the lost
/// COMMIT again.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_write_that_is_cut_short() {
    let (db, mut admin) = throwaway().await;
    let mut blocker = PgConnection::connect(&std::env::var("ENO_CORE_TEST_DB").unwrap())
        .await
        .unwrap();
    let log = Log::default();
    let _logging = tracing::subscriber::set_default(log.clone());
    let store = quiet(&db);
    store.record(
        "2026-10-16",
        "marketplace",
        &[op("lcp", "home|failed", 1, 1)],
    );
    blocker
        .execute("begin; lock table rum_daily")
        .await
        .unwrap();
    let writing = tokio::spawn({
        let store = store.clone();
        async move { store.flush(NOW).await }
    });
    // Until it waits for the lock.
    let waiting = "select pid from pg_stat_activity where datname = current_database() and wait_event_type = 'Lock' and query like '%rum_daily%'";
    let pid: i32 = loop {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let found = sqlx::query_scalar(waiting).fetch_optional(&mut admin).await;
        if let Some(pid) = found.unwrap() {
            break pid;
        }
    };
    // A second flush is refused, but the limiter forgets.
    assert!(store.allow_beacon("a", 1, NOW - 60_000));
    assert_eq!(store.flush(NOW).await, None);
    assert!(store.0.state().limiter.is_empty());
    store.record("2026-10-16", "marketplace", &numbered(0, MAX_PENDING_ROWS));
    // Postgres says that it ends the session: nothing was saved, and the row no longer fits.
    sqlx::query("select pg_terminate_backend($1)")
        .bind(pid)
        .execute(&mut admin)
        .await
        .unwrap();
    assert_eq!(writing.await.unwrap(), None);
    assert_eq!(log.take(), ["rum.flush"]);
    blocker.execute("rollback").await.unwrap();
    let done = store.flush(NOW).await;
    let all = Flushed {
        rows: MAX_PENDING_ROWS,
        dropped: 1,
    };
    assert_eq!(done, Some(all));
    assert_eq!(log.take(), ["rum.flush"]);
    assert_eq!(text(&mut admin, SUM).await.unwrap(), "20000 20000");

    // Nobody can say whether a write was saved whose connection ends during COMMIT: it is not counted again.
    sqlx::raw_sql(
        "truncate rum_daily;
         create function rum_end() returns trigger language plpgsql as $$ begin perform pg_terminate_backend(pg_backend_pid()); return null; end $$;
         create constraint trigger rum_end after insert on rum_daily deferrable initially deferred for each row execute function rum_end()",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    store.record("2026-10-16", "marketplace", &[op("lcp", "home|x", 1, 1)]);
    let answer = store.flush(NOW).await;
    sqlx::raw_sql("drop trigger rum_end on rum_daily; drop function rum_end()")
        .execute(&mut admin)
        .await
        .unwrap();
    assert_eq!(answer, None);
    assert_eq!(log.take(), ["rum.flush"]);
    assert!(store.0.state().pending.is_empty());

    // A flush that is dropped does not refuse the ones after it.
    store.record("2026-10-16", "marketplace", &[op("lcp", "home|x", 1, 1)]);
    let cut = tokio::time::timeout(Duration::ZERO, store.flush(NOW)).await;
    assert!(cut.is_err());
    assert!(store.flush(NOW).await.is_some());
}

/// No server there: the rows wait for the next flush.
#[tokio::test]
async fn without_a_connection_nothing_is_lost() {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:1/none").unwrap();
    let store = quiet(&Db::open(&config).unwrap());
    let ops = [op("lcp", "home|x", 1, 1), op("inp", "home|x", 1, 0)];
    store.record("2026-10-16", "marketplace", &ops);
    assert_eq!(store.flush(NOW).await, None);
    store.record("2026-10-16", "marketplace", &ops);
    let state = store.0.state();
    let rows: Vec<_> = state
        .pending
        .values()
        .map(|row| (row.family.as_str(), row.n))
        .collect();
    assert_eq!(rows, [("lcp", 2), ("inp", 0)]);
    assert!(!state.flushing);
}

/// The timer: the first tick comes 30 seconds after the first call, and none after the service was told to stop.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_timer_writes() {
    let (db, mut admin) = throwaway().await;
    let store = RumStore::new(db.clone());
    store.record("2026-10-16", "marketplace", &[]);
    store.record("2026-10-16", "marketplace", &[op("lcp", "home|x", 1, 1)]);
    tokio::time::sleep(FLUSH_EVERY - Duration::from_secs(1)).await;
    assert_eq!(text(&mut admin, SUM).await.unwrap(), "0 0");
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(text(&mut admin, SUM).await.unwrap(), "1 1");
    db.stop_jobs();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(Arc::strong_count(&store.0), 1);
}
