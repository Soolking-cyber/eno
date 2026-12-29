//! What a connection goes through between two requests. The login may hold 26 connections: run with
//! `--test-threads=4`, as scripts/db-gate/test.sh does.

mod common;

use std::time::{Duration, Instant};

use eno_db::{Db, DbConfig, DbError, DbErrorKind, RoleCheck, Window};
use eno_guard::{Limit, RateLimiter};
use sqlx::{Connection, PgConnection};

/// For the tests that open more than two connections.
static CROWD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const DAY: Window = Window::hours(24);

/// The service with one connection, so that every request meets the one before it.
async fn single() -> Db {
    let config = DbConfig::new(&common::url("eno_rust_bench"))
        .and_then(|c| c.max_connections(1))
        .expect("config");
    Db::connect(&config).await.expect("connect")
}

async fn pid(db: &Db) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(db)
        .await
        .expect("pid")
}

fn unique(name: &str) -> String {
    format!("{name}-{}", eno_db::cuid())
}

/// Holds the counter of one limit, so that the next attempt has to wait.
async fn hold_counter<'c>(
    owner: &'c mut PgConnection,
    key: &str,
) -> sqlx::Transaction<'c, sqlx::Postgres> {
    let mut held = owner.begin().await.expect("begin");
    sqlx::query("SELECT remaining FROM rl_check('gate-pool', $1, 5, 86400)")
        .bind(key)
        .execute(&mut *held)
        .await
        .expect("hold");
    held
}

#[tokio::test]
async fn a_visitor_who_leaves_during_a_rate_limit_costs_no_connection() {
    let db = single().await;
    let before = pid(&db).await;
    let mut owner = common::owner().await;
    let key = unique("leave");
    let held = hold_counter(&mut owner, &key).await;
    let call = db.rate_limit("gate-pool", &key, 5, DAY);
    assert!(
        tokio::time::timeout(Duration::from_millis(200), call)
            .await
            .is_err()
    );
    held.commit().await.expect("release");
    assert_eq!(pid(&db).await, before);
    // The attempt was counted although nobody waited for it.
    assert_eq!(
        db.rate_limit("gate-pool", &key, 5, DAY).await.remaining,
        2,
        "one of the owner, one left, one now"
    );
}

#[tokio::test]
async fn a_share_leaves_places_to_the_others() {
    let _alone = CROWD.lock().await;
    let config = DbConfig::new(&common::url("eno_rust_bench"))
        .and_then(|c| c.max_connections(4))
        .expect("config");
    let db = Db::connect(&config).await.expect("connect");
    let share = db.with_share(2);
    let slow = || {
        let share = share.clone();
        tokio::spawn(async move {
            sqlx::query("SELECT pg_sleep(1)").execute(&share).await?;
            Ok::<_, sqlx::Error>(())
        })
    };
    let started = Instant::now();
    let six: Vec<_> = (0..6).map(|_| slow()).collect();
    tokio::time::sleep(Duration::from_millis(300)).await;
    // The others have the third place for page reads, and a counter the last one.
    pid(&db).await;
    assert!(
        db.rate_limit("gate-pool", &unique("share"), 5, DAY)
            .await
            .success
    );
    assert!(
        share
            .rate_limit("gate-pool", &unique("share"), 5, DAY)
            .await
            .success
    );
    assert!(
        started.elapsed() < Duration::from_millis(900),
        "{:?}",
        started.elapsed()
    );
    for one in six {
        one.await.expect("task").expect("read");
    }
    assert!(started.elapsed() >= Duration::from_secs(3));
}

#[tokio::test]
async fn a_part_of_a_share_counts_in_the_share() {
    let _alone = CROWD.lock().await;
    let config = DbConfig::new(&common::url("eno_rust_bench"))
        .and_then(|c| c.max_connections(6))
        .expect("config");
    let db = Db::connect(&config).await.expect("connect");
    let share = db.with_share(3);
    let part = share.with_share(1);
    let slow = |db: &Db| {
        let db = db.clone();
        tokio::spawn(async move {
            sqlx::query("SELECT pg_sleep(1.5), 7")
                .execute(&db)
                .await
                .map(drop)
        })
    };
    let started = Instant::now();
    let all = [&part, &part, &share, &share, &share].map(slow);
    tokio::time::sleep(Duration::from_millis(700)).await;
    let running: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity WHERE state = 'active' AND query = 'SELECT pg_sleep(1.5), 7'",
    )
    .fetch_one(&mut common::owner().await)
    .await
    .expect("activity");
    assert_eq!(running, 3);
    for one in all {
        one.await.expect("task").expect("read");
    }
    assert!(started.elapsed() >= Duration::from_secs(3));
}

#[tokio::test]
async fn a_read_with_a_limit_ends_in_time_and_leaves_nothing_running() {
    let _alone = CROWD.lock().await;
    let db = common::service().await;
    let limited = db.with_share(1).with_limit(Duration::from_secs(2));
    let slow = || async {
        let (read, halt) = eno_db::watch(async {
            let started = Instant::now();
            let read = sqlx::query("SELECT pg_sleep(20)").execute(&limited).await;
            let more = sqlx::query("SELECT 1").execute(&limited).await;
            (read.is_err(), started.elapsed(), more.is_ok())
        })
        .await;
        (read.0, read.1.as_secs(), read.2, halt)
    };
    // The first has the place until its time is over; the second waits for half of its own, and for nothing after that.
    let (first, second) = tokio::join!(slow(), slow());
    assert_eq!(first, (true, 2, true, Some(eno_db::Halt::TooLong)));
    assert_eq!(second, (true, 1, false, Some(eno_db::Halt::NoPlace)));
    tokio::time::sleep(Duration::from_secs(3)).await;
    let running: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity WHERE state = 'active' AND query LIKE 'SELECT pg_sleep(20)%'",
    )
    .fetch_one(&mut common::owner().await)
    .await
    .expect("activity");
    assert_eq!(running, 0);
    // Without a limit it may take longer than that.
    sqlx::query("SELECT pg_sleep(3)")
        .execute(&db)
        .await
        .expect("read");
}

#[tokio::test]
async fn several_locks_one_after_the_other_are_waited_for() {
    let db = common::service().await;
    let keys = [unique("a"), unique("b")];
    let entries: Vec<_> = keys.iter().map(|k| (k.clone(), 1.into())).collect();
    let minute = Duration::from_secs(60);
    db.kv().set_many(&entries, minute).await.expect("first");
    // Each is let go within the ten seconds a lock may take, both together only after sixteen.
    let holders = keys
        .clone()
        .into_iter()
        .zip([8, 16])
        .map(|(key, seconds)| async move {
            let mut owner = common::owner().await;
            let mut held = owner.begin().await.expect("begin");
            sqlx::query("SELECT kv_set($1, '0', 60, false)")
                .bind(&key)
                .execute(&mut *held)
                .await
                .expect("hold");
            tokio::time::sleep(Duration::from_secs(seconds)).await;
            held.commit().await.expect("release");
        });
    let started = Instant::now();
    let write = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let entries: Vec<_> = keys.iter().map(|k| (k.clone(), 2.into())).collect();
        db.kv().set_many(&entries, minute).await
    };
    let (_, written) = tokio::join!(futures_util::future::join_all(holders), write);
    written.expect("both saved");
    assert!(started.elapsed() > Duration::from_secs(15));
    let saved = db.kv().get_many::<i64>(&keys).await.expect("read");
    assert!(
        saved.values().all(|v| *v == 2) && saved.len() == 2,
        "{saved:?}"
    );
}

#[tokio::test]
async fn a_limit_does_not_queue_behind_a_full_pool() {
    let db = single().await;
    let slow = tokio::spawn({
        let db = db.clone();
        async move { sqlx::query("SELECT pg_sleep(8)").fetch_all(&db).await }
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    let started = Instant::now();
    let strict = db.rate_limit_strict("gate-pool", "full", 5, DAY).await;
    let waited = started.elapsed();
    assert!(!strict.success);
    assert!(
        waited > Duration::from_secs(2) && waited < Duration::from_secs(6),
        "{waited:?}"
    );
    slow.await.expect("task").expect("the read itself");
}

/// Slow pages take every place they can get. A limit must still count, and the slot is still ready.
#[tokio::test]
async fn slow_pages_leave_a_place_for_limits_and_readiness() {
    let _alone = CROWD.lock().await;
    let config = DbConfig::new(&common::url("eno_rust_bench")).and_then(|c| c.max_connections(4));
    let db = Db::connect(&config.expect("config")).await;
    let db = db.expect("connect");
    let pages: Vec<_> = (0..6)
        .map(|_| {
            let db = db.clone();
            tokio::spawn(async move { sqlx::query("SELECT pg_sleep(5)").execute(&db).await })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let started = Instant::now();
    let key = unique("busy");
    for left in [4, 3, 2] {
        assert_eq!(
            db.rate_limit("gate-pool", &key, 5, DAY).await.remaining,
            left
        );
    }
    db.ready().await.expect("ready");
    assert!(started.elapsed() < Duration::from_secs(2));
    for page in pages {
        page.await.expect("task").expect("every page is answered");
    }
}

/// A read that waited 28 seconds and then ran out of time says that, and does not call the connection dead.
#[tokio::test]
async fn a_long_wait_is_not_taken_for_a_dead_connection() {
    let db = single().await;
    let first = sqlx::query("SELECT pg_sleep(28)").execute(&db);
    let second = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        sqlx::query("SELECT pg_sleep(20)").execute(&db).await
    };
    let (first, second) = tokio::join!(first, second);
    first.expect("the first read");
    let error = DbError::from(second.expect_err("no time left"));
    assert_eq!(error.kind(), DbErrorKind::PoolTimeout);
}

/// No route sets a limit, and none can forget one.
#[tokio::test]
async fn a_read_on_a_silent_connection_ends_by_itself() {
    let (silence, silent) = tokio::sync::watch::channel(false);
    let db = common::through_proxy(silent).await;
    pid(&db).await;
    silence.send(true).expect("silence");
    let started = Instant::now();
    let read = sqlx::query("SELECT 1").fetch_all(&db);
    let answer = tokio::time::timeout(Duration::from_secs(50), read).await;
    let error = DbError::from(answer.expect("a limit").expect_err("silence"));
    assert_eq!(error.kind(), DbErrorKind::Connection);
    let waited = started.elapsed().as_secs();
    assert!((30..36).contains(&waited), "{waited} s");
    pid(&db).await;
    drop(silence);
}

#[tokio::test]
async fn a_rate_limit_on_a_silent_connection_answers_and_gives_its_place_back() {
    let (silence, silent) = tokio::sync::watch::channel(false);
    let db = common::through_proxy(silent).await;
    pid(&db).await;
    silence.send(true).expect("silence");
    let started = Instant::now();
    assert!(db.rate_limit("gate-pool", "silent", 5, DAY).await.success);
    let waited = started.elapsed().as_secs();
    assert!((12..20).contains(&waited), "{waited} s");
    db.kv()
        .set("gate-silent", &1, Some(Duration::from_secs(60)))
        .await
        .expect("a fresh connection");
    assert!(started.elapsed() < Duration::from_secs(25));
    drop(silence);
}

/// Silence while a connection rests is found before it is used.
#[tokio::test]
async fn a_rested_silent_connection_is_replaced_before_use() {
    let (silence, silent) = tokio::sync::watch::channel(false);
    let db = common::through_proxy(silent).await;
    silence.send(true).expect("silence");
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let started = Instant::now();
    pid(&db).await;
    assert!(started.elapsed() < Duration::from_secs(4));
    drop(silence);
}

/// Asked one by one they would take longer than a rate limit waits, and it would let the request pass uncounted.
#[tokio::test]
async fn many_silent_connections_are_replaced_at_once() {
    let _alone = CROWD.lock().await;
    let (silence, silent) = tokio::sync::watch::channel(false);
    let db = common::through_proxy_with(silent, 5).await;
    let open = (0..4).map(|_| sqlx::query("SELECT pg_sleep(0.3)").execute(&db));
    for one in futures_util::future::join_all(open).await {
        one.expect("open");
    }
    tokio::time::sleep(Duration::from_millis(1200)).await;
    silence.send(true).expect("silence");
    let key = unique("many");
    let counted = db.rate_limit_strict("gate-pool", &key, 5, DAY);
    assert!(counted.await.success);
    drop(silence);
}

async fn backends(name: &str) -> i64 {
    let mut owner = common::owner().await;
    sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE query LIKE '%' || $1 || '%' AND pid <> pg_backend_pid()")
        .bind(name)
        .fetch_one(&mut owner)
        .await
        .expect("activity")
}

/// Its connection is closed after five seconds; Postgres must notice, or abandoned pages would pile up beyond the pool.
#[tokio::test]
async fn what_an_abandoned_read_started_ends_too() {
    let db = single().await;
    let read = sqlx::query("SELECT pg_sleep(25) /* gate-abandoned */").execute(&db);
    assert!(
        tokio::time::timeout(Duration::from_millis(300), read)
            .await
            .is_err()
    );
    assert_eq!(backends("gate-abandoned").await, 1);
    tokio::time::sleep(Duration::from_secs(8)).await;
    assert_eq!(backends("gate-abandoned").await, 0);
}

#[tokio::test]
async fn a_quiet_service_gives_its_connections_back() {
    let config = DbConfig::new(&common::url("eno_rust_bench")).expect("url");
    let db = Db::connect(&config.idle_limit(Duration::from_secs(1))).await;
    let db = db.expect("connect");
    sqlx::query("SELECT 1 /* gate-quiet */")
        .execute(&db)
        .await
        .expect("read");
    assert_eq!(backends("gate-quiet").await, 1);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(backends("gate-quiet").await, 0);
    pid(&db).await;
}

/// The row arrives, then the error: `sqlx` alone would leave it for whoever has the connection next.
#[tokio::test]
async fn an_error_after_the_first_row_stays_with_its_own_request() {
    let db = single().await;
    let read = sqlx::query_scalar::<_, i32>("SELECT 6 / (3 - x) FROM generate_series(1, 3) x");
    let error = DbError::from(read.fetch_one(&db).await.expect_err("division by zero"));
    assert_eq!(error.sqlstate().as_deref(), Some("22012"));
    pid(&db).await;
}

#[tokio::test]
async fn nothing_that_outlives_its_request_can_be_sent() {
    let db = single().await;
    let mine = pid(&db).await;
    for sql in ["BEGIN", "SET statement_timeout = 0", "LISTEN x"] {
        assert!(sqlx::query(sql).execute(&db).await.is_err(), "{sql}");
    }
    assert!(sqlx::raw_sql("SELECT 1; BEGIN").execute(&db).await.is_err());
    // A transaction that fails, and one that panics, leave nothing open either.
    let failed: Result<(), DbError> = db
        .transaction(|tx| {
            Box::pin(async move {
                sqlx::query("SELECT 1 / 0").execute(&mut **tx).await?;
                Ok(())
            })
        })
        .await;
    assert!(failed.is_err());
    let mut owner = common::owner().await;
    let state: String = sqlx::query_scalar("SELECT state FROM pg_stat_activity WHERE pid = $1")
        .bind(mine)
        .fetch_one(&mut owner)
        .await
        .expect("the same connection still");
    assert_eq!(state, "idle");
}

#[tokio::test]
async fn a_connection_postgres_ended_is_not_used_again() {
    let db = single().await;
    let mut owner = common::owner().await;
    for rest in [1200, 0] {
        let old = pid(&db).await;
        let read = tokio::spawn({
            let db = db.clone();
            // At rest in the first round, in the middle of a read in the second.
            async move {
                if rest == 0 {
                    let _ = sqlx::query("SELECT pg_sleep(5)").execute(&db).await;
                }
            }
        });
        tokio::time::sleep(Duration::from_millis(200)).await;
        sqlx::query("SELECT pg_terminate_backend($1)")
            .bind(old)
            .execute(&mut owner)
            .await
            .expect("terminate");
        tokio::time::sleep(Duration::from_millis(rest)).await;
        read.await.expect("task");
        assert_ne!(pid(&db).await, old);
    }
}

#[tokio::test]
async fn the_guard_and_the_crate_share_one_budget() {
    let db = common::service().await;
    let key = unique("guard");
    let limit = Limit {
        bucket: "gate-pool",
        max: 3,
        window_sec: 86_400,
        strict: true,
    };
    assert!(RateLimiter::check(&db, &limit, &key).await.allowed);
    assert_eq!(db.rate_limit("gate-pool", &key, 3, DAY).await.remaining, 1);
    assert!(eno_guard::enforce(&db, &limit, &key).await.is_ok());
    let refused = RateLimiter::check(&db, &limit, &key).await;
    assert!(!refused.allowed && (1..=86_400).contains(&refused.reset_sec));
    // Without a database, `strict` decides.
    let gone = Db::open(&DbConfig::new("postgres://x@127.0.0.1:1/x").expect("url")).expect("open");
    for strict in [true, false] {
        let limit = Limit { strict, ..limit };
        let verdict = RateLimiter::check(&gone, &limit, &key).await;
        assert_eq!((verdict.allowed, verdict.reset_sec), (!strict, 86_400));
    }
}

async fn ready(user: &str) -> u16 {
    use tower::ServiceExt;
    let url = common::url(user);
    let db = eno_server::database(|_| Some(url.clone())).expect("url");
    let guard = eno_guard::Guard::new(eno_guard::Settings::default()).expect("guard");
    let pilot = eno_server::pilot(|_| None).expect("pilot");
    let request = axum::http::Request::get("/readyz")
        .body(axum::body::Body::empty())
        .expect("request");
    let answer = eno_server::app(guard, pilot, db)
        .expect("app")
        .oneshot(request)
        .await;
    answer.expect("answer").status().as_u16()
}

#[tokio::test]
async fn the_server_is_ready_only_with_its_own_login() {
    assert_eq!(ready("eno_rust_bench").await, 200);
    assert_eq!(
        ready("postgres").await,
        503,
        "a login that can do everything"
    );
    assert!(common::connect_as("postgres", RoleCheck::Off).await.is_ok());
}
