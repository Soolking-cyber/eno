//! Against what `offer-guard.ts` did on the same rows (oracle `guard.ts`).
#![allow(clippy::unwrap_used)]

use eno_db::{DbConfig, RoleCheck};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

/// The statement before the attempt, the buyer, whether the trust write fails, penalties, log lines, rows left.
type Step = (String, Uuid, bool, usize, usize, String);

/// `SHARED_LIB_35_DB="$(fleetdb shared-lib-35)"`: a throwaway database. Its key-value table is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_penalties_and_rows_as_typescript() {
    let url = std::env::var("SHARED_LIB_35_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut lines = include_str!("../tests/fixtures/shared-lib-35-guard.jsonl").lines();
    let state: String = serde_json::from_str(lines.next().unwrap()).unwrap();
    let mut steps = 0;
    for line in lines {
        let (sql, buyer, broken, penalties, logged, left): Step =
            serde_json::from_str(line).unwrap();
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut admin)
            .await
            .unwrap();
        let mut calls = 0;
        let done = attempt(&db, buyer, async || {
            calls += 1;
            if broken {
                Err("trust write failed".to_owned())
            } else {
                Ok(())
            }
        })
        .await;
        assert_eq!(calls, penalties, "{line}");
        assert_eq!(usize::from(done.is_err()), logged, "{line}: {done:?}");
        let now: String = sqlx::query_scalar(AssertSqlSafe(state.clone()))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        assert_eq!(now, left, "{line}");
        steps += 1;
    }
    assert_eq!(steps, 17);
}

/// A database that is not there: a log line, and nothing else.
#[tokio::test]
async fn a_lost_database_punishes_nobody() {
    let config = DbConfig::new("postgresql://postgres@127.0.0.1:9/none")
        .unwrap()
        .role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    record_fixed_price_offer_attempt(&db, Uuid::nil()).await;
}
