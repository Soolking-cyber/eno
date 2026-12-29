//! The wait for the report against what `oracle/loop.ts` recorded from the TypeScript. The end itself is in `session_start_tests.rs`.
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;

use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};

use super::*;

fn no_database() -> Db {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    Db::open(&config.role_check(RoleCheck::Off)).unwrap()
}

#[tokio::test(start_paused = true)]
async fn the_report_is_asked_for_as_often_as_in_typescript() {
    let db = no_database();
    let mut seen = 0;
    for line in include_str!("../tests/fixtures/area-classroom-4-loop.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let script = case[0].as_array().unwrap();
        let (start, asked) = (Instant::now(), RefCell::new(Vec::new()));
        let build = || {
            let n = asked.borrow().len().min(script.len() - 1);
            let at = u64::try_from(start.elapsed().as_millis()).unwrap();
            asked.borrow_mut().push(at);
            async move {
                sleep(Duration::from_millis(script[n][1].as_u64().unwrap())).await;
                match script[n][0].as_str().unwrap() {
                    "waiting" => Ok(BuildOutcome::Waiting),
                    "ready" => Ok(BuildOutcome::Ready),
                    "failed" => Ok(BuildOutcome::Failed),
                    "pending" => Ok(BuildOutcome::Pending),
                    "skipped" => Ok(BuildOutcome::Skipped),
                    _ => Err(DbError::from(sqlx::Error::RowNotFound)),
                }
            }
        };
        report(&db, build).await;
        assert_eq!(json!(*asked.borrow()), case[1], "{line}");
        seen += 1;
    }
    assert_eq!(seen, 17);
}

#[tokio::test(start_paused = true)]
async fn a_service_that_stops_leaves_the_report_to_the_sweep() {
    let db = no_database();
    db.stop_jobs();
    let asked = RefCell::new(0);
    let build = || {
        *asked.borrow_mut() += 1;
        async { Ok(BuildOutcome::Waiting) }
    };
    report(&db, build).await;
    assert_eq!(*asked.borrow(), 1);
}
