//! Against what `oracle/db.ts` recorded: `loadUcpCounts` twice on the same rows, the second time from its memory.
#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;
use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use std::sync::atomic::{AtomicUsize, Ordering};

fn open(url: &str) -> Db {
    Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

fn cache(db: Db, allowed: Option<&str>) -> UcpCountsCache {
    let config = EditionConfig::from_env(|name| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.test".to_owned()),
        "MARKETPLACE_ALLOWED_OWNER_EMAILS" => allowed.map(str::to_owned),
        _ => None,
    });
    UcpCountsCache::new(db.clone(), EditionScope::new(db, &config.unwrap()))
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn counts_as_typescript_on_the_same_rows() {
    let url = std::env::var("GAP_LIB_3_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let db = open(&url);
    let mut sql = PgConnection::connect(&url).await.unwrap();
    let recordings = [
        (None, include_str!("../tests/fixtures/gap-lib-3-ucp.jsonl")),
        (
            Some("kite@example.test,gmbr@example.test"),
            include_str!("../tests/fixtures/gap-lib-3-ucp-allowed.jsonl"),
        ),
    ];
    for (allowed, recorded) in recordings {
        let mut lines = recorded.lines();
        let setup: Vec<String> = serde_json::from_str(lines.next().unwrap()).unwrap();
        let (mut seen, mut counted) = (0, 0);
        for line in lines {
            let case: Value = serde_json::from_str(line).unwrap();
            for statement in &setup {
                let query = sqlx::query(AssertSqlSafe(statement.clone()));
                let query = if statement.contains("$1") {
                    query.bind(line)
                } else {
                    query
                };
                query.execute(&mut sql).await.unwrap();
            }
            let cache = cache(db.clone(), allowed);
            let ours = [cache.load().await, cache.load().await];
            assert_eq!(json!(ours), case["out"], "{line}");
            seen += 1;
            counted += usize::from(ours[0].is_some());
        }
        assert!(seen > 50 && counted > 10, "{seen} {counted}");
    }
    // Without a desk nothing is served, as in TypeScript.
    sqlx::query(r#"UPDATE "Seller" SET "ownerId" = NULL"#)
        .execute(&mut sql)
        .await
        .unwrap();
    assert_eq!(cache(db, None).load().await, None);
}

const COUNTS: UcpCounts = UcpCounts {
    partners: 3,
    imported: 120,
};
const SHORT: Limits = Limits {
    keep: Duration::from_secs(600),
    wait: Duration::from_millis(50),
    read: Duration::from_secs(60),
};
const PATIENT: Limits = Limits {
    wait: Duration::from_secs(20),
    ..SHORT
};

/// Nothing connects to that address before a query is sent.
fn idle() -> UcpCountsCache {
    cache(open("postgresql://postgres@127.0.0.1:9/none"), None)
}

async fn good(reads: Arc<AtomicUsize>, after: u64) -> Result<UcpCounts, Arc<str>> {
    reads.fetch_add(1, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(after)).await;
    Ok(COUNTS)
}

#[tokio::test]
async fn callers_share_a_read_and_its_counts_are_kept() {
    let (cache, reads) = (idle(), Arc::new(AtomicUsize::new(0)));
    let load = || cache.0.load(PATIENT, good(Arc::clone(&reads), 30));
    let (first, second) = tokio::join!(load(), load());
    assert_eq!((first, second), (Some(COUNTS), Some(COUNTS)));
    assert_eq!(load().await, Some(COUNTS));
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    let expired = Limits {
        keep: Duration::ZERO,
        ..PATIENT
    };
    cache.0.load(expired, good(Arc::clone(&reads), 0)).await;
    assert_eq!(reads.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_slow_read_serves_the_next_caller() {
    let (cache, reads) = (idle(), Arc::new(AtomicUsize::new(0)));
    let slow = || cache.0.load(SHORT, good(Arc::clone(&reads), 200));
    assert_eq!(slow().await, None);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(slow().await, Some(COUNTS));
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_failure_is_not_remembered_and_old_counts_do_not_stand_in() {
    let cache = idle();
    let failed = async || {
        let read = async { Err("away".into()) };
        cache.0.load(PATIENT, read).await
    };
    assert_eq!(failed().await, None);
    let panics = async { panic!("on purpose") };
    assert_eq!(cache.0.load(PATIENT, panics).await, None);
    let given_up = Limits {
        read: Duration::from_millis(20),
        ..PATIENT
    };
    assert_eq!(cache.0.load(given_up, std::future::pending()).await, None);
    let reads = Arc::new(AtomicUsize::new(0));
    assert_eq!(cache.0.load(PATIENT, good(reads, 0)).await, Some(COUNTS));
    lock(&cache.0.state).kept = Some((Instant::now(), COUNTS));
    let expired = Limits {
        keep: Duration::ZERO,
        ..PATIENT
    };
    let read = async { Err("away".into()) };
    assert_eq!(cache.0.load(expired, read).await, None);
}
