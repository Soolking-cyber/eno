//! Against what `oracle/runtime.ts` recorded, with clocks and a pool of its own, and against a real pool.
#![allow(clippy::unwrap_used)]

use super::*;
use eno_db::{DbConfig, RoleCheck, sqlx};
use serde_json::{Value, json};
use std::sync::Mutex;

fn pool(v: &Value) -> PoolStatus {
    let n = |i: usize| usize::try_from(v[i].as_u64().unwrap()).unwrap();
    PoolStatus {
        total: n(0),
        idle: n(1),
        waiting: n(2),
    }
}

#[test]
fn every_recorded_call() {
    let mut window = Window::default();
    let (mut lines, mut calls) = (0, 0);
    for line in include_str!("../tests/fixtures/gap-lib-3-runtime.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        if let Some(ns) = case["ns"].as_f64() {
            let ours = stringify(&lag_ms(ns)).unwrap();
            assert_eq!(ours, stringify(&case["out"]).unwrap(), "{line}");
        } else if case["line"].is_string() {
            for sample in case["samples"].as_array().unwrap() {
                window.sample(pool(sample));
            }
            let at = |i: usize| case["ticks"][i].as_u64().unwrap();
            let ticks = Ticks {
                p50: at(0),
                p99: at(1),
                max: at(2),
            };
            let rss = vm_rss_mb(case["status"].as_str().unwrap());
            let ours = window.line(ticks, None, rss, pool(&case["end"])).unwrap();
            assert_eq!(json!(format!("[eno-runtime] {ours}")), case["line"]);
            lines += 1;
        } else {
            let ours = vm_rss_mb(case["status"].as_str().unwrap());
            assert_eq!(json!(ours), case["out"], "{line}");
        }
        calls += 1;
    }
    assert!(lines > 50 && calls > 200);
}

#[test]
fn ranks_and_shares() {
    let mut ticks: Vec<u64> = (1..=1000).rev().collect();
    let taken = Ticks::take(&mut ticks);
    assert_eq!((taken.p50, taken.p99, taken.max), (500, 990, 1000));
    assert!(ticks.is_empty());
    let none = Ticks::take(&mut ticks);
    assert_eq!((none.p50, none.p99, none.max), (0, 0, 0));
    let one = Ticks::take(&mut vec![7]);
    assert_eq!((one.p50, one.p99, one.max), (7, 7, 7));

    let second = Duration::from_secs(1);
    assert_eq!(utilization(second, 4, second), Some(0.25));
    assert_eq!(
        utilization(Duration::from_micros(123_456), 1, second),
        Some(0.123)
    );
    assert_eq!(utilization(second * 9, 4, second), Some(1.0));
    assert_eq!(utilization(second, 4, Duration::ZERO), None);
    assert_eq!(utilization(second, 0, second), None);
}

fn away() -> Db {
    Db::open(&DbConfig::new("postgresql://postgres@127.0.0.1:9/none").unwrap()).unwrap()
}

#[tokio::test]
async fn a_line_every_window_until_the_server_stops() {
    let db = away();
    let lines = std::sync::Arc::new(Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&lines);
    let task = tokio::spawn(watch(db.clone(), Duration::from_millis(300), move |line| {
        seen.lock().unwrap().push(line.to_owned());
    }));
    tokio::time::sleep(Duration::from_millis(500)).await;
    // The one worker stands still, and the next line says so.
    std::thread::sleep(Duration::from_millis(200));
    tokio::time::sleep(Duration::from_millis(400)).await;
    db.stop_jobs();
    task.await.unwrap();
    let lines = lines.lock().unwrap();
    assert!(lines.len() >= 2, "{lines:?}");
    let parsed = lines.iter().map(|l| serde_json::from_str(l).unwrap());
    let parsed: Vec<Value> = parsed.collect();
    let worst = parsed.iter().map(|l| l["lagMax"].as_f64().unwrap());
    assert!(worst.fold(0.0, f64::max) >= 150.0, "{lines:?}");
    for line in &parsed {
        let idle = json!({ "total": 0, "idle": 0, "busyMax": 0, "waitingMax": 0, "waitingPct": 0 });
        assert_eq!(stringify(&line["pool"]).unwrap(), stringify(&idle).unwrap());
        assert!((0.0..=1.0).contains(&line["elu"].as_f64().unwrap()));
    }
}

#[tokio::test]
async fn it_starts_once() {
    let db = away();
    let first = start_runtime_stats(db.clone());
    let second = start_runtime_stats(db.clone());
    second.await.unwrap();
    assert!(!first.is_finished());
    db.stop_jobs();
    first.await.unwrap();
}

/// `pool_status` of eno-db: three places, one of them only for short work.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_pool_says_who_waits() {
    let url = std::env::var("GAP_LIB_3_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config.max_connections(3).unwrap()).unwrap();
    assert_eq!(db.pool_status(), PoolStatus::default());
    let mut reads = Vec::new();
    for _ in 0..5 {
        let db = db.clone();
        reads.push(tokio::spawn(async move {
            let sleep = sqlx::query("SELECT pg_sleep(1.5)");
            sleep.fetch_one(&db).await.map(|_| ())
        }));
    }
    tokio::time::sleep(Duration::from_millis(700)).await;
    let status = |total, idle, waiting| PoolStatus {
        total,
        idle,
        waiting,
    };
    assert_eq!(db.pool_status(), status(2, 0, 3));
    // Short work passes the queue.
    db.ready().await.unwrap();
    assert_eq!(db.pool_status(), status(3, 1, 3));
    // Whoever gives up waits no more.
    reads.pop().unwrap().abort();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(db.pool_status().waiting, 2);
    for read in reads {
        read.await.unwrap().unwrap();
    }
    let done = db.pool_status();
    assert_eq!((done.idle, done.waiting), (done.total, 0));
}
