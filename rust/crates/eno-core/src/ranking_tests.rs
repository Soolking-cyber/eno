#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

/// Written by `w/shared-lib-44/oracle/db.ts`: what the TypeScript left in the table, step by step. `-9` is "not written".
#[derive(Deserialize)]
struct Recorded {
    setup: Vec<String>,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    call: String,
    args: Vec<Value>,
    #[serde(default)]
    before: Vec<String>,
    #[serde(default)]
    after: Vec<String>,
    touched: Option<u64>,
    error: Option<String>,
    rows: BTreeMap<String, f64>,
    changed: usize,
}

async fn run(admin: &mut PgConnection, sql: &[String]) {
    for sql in sql {
        sqlx::query(AssertSqlSafe(sql.clone()))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

async fn start() -> (Db, PgConnection) {
    let url = std::env::var("SHARED_LIB_44_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    (db, PgConnection::connect(&url).await.unwrap())
}

/// `SHARED_LIB_44_DB="$(fleetdb shared-lib-44)"`: it is emptied. The tests of the unit run one after the other.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_scores_and_failures_of_the_typescript() {
    let (db, mut admin) = start().await;
    let recorded: Recorded =
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-44-ranking.json")).unwrap();
    run(&mut admin, &recorded.setup).await;
    let clear = r#"UPDATE "Listing" SET "rankScore" = -9"#.to_owned();
    for (n, step) in recorded.steps.iter().enumerate() {
        run(&mut admin, std::slice::from_ref(&clear)).await;
        run(&mut admin, &step.before).await;
        let text = |i: usize| step.args[i].as_str();
        let (mut touched, mut error) = (None, None);
        match step.call.as_str() {
            "one" => recompute_rank_score_for_listing(&db, text(0).unwrap()).await,
            "many" => {
                let ids: Vec<String> = serde_json::from_value(step.args[0].clone()).unwrap();
                recompute_rank_score_for_listings(&db, &ids, text(1)).await;
            }
            "seller" => recompute_rank_score_for_seller(&db, text(0).unwrap()).await,
            "sweep" => match recompute_rank_score_all_active(&db).await {
                Ok(rows) => touched = Some(rows),
                Err(SweepError::Db(_)) => error = Some("database".to_owned()),
                Err(other) => error = Some(other.to_string()),
            },
            other => panic!("{other}"),
        }
        assert_eq!((touched, error), (step.touched, step.error.clone()), "{n}");
        run(&mut admin, &step.after).await;
        let rows: Vec<(String, f64)> = sqlx::query_as(
            r#"SELECT id, "rankScore" FROM "Listing" WHERE "rankScore" <> -9 ORDER BY id"#,
        )
        .fetch_all(&mut admin)
        .await
        .unwrap();
        assert_eq!(rows.len(), step.changed, "{n}");
        let rows: BTreeMap<_, _> = rows
            .into_iter()
            .filter(|(id, _)| !id.starts_with('L'))
            .collect();
        assert!(rows.keys().eq(step.rows.keys()), "{n}: {rows:?}");
        for (id, want) in &step.rows {
            // Both runs age by the seconds since their setup: a second is 1.2e-7.
            assert!((rows[id] - want).abs() < 2e-6, "{n} {id}: {}", rows[id]);
        }
    }
    assert_eq!(recorded.steps.len(), 35);
    let edited: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM "Listing" WHERE "updatedAt" <> '2026-01-01'"#)
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert_eq!(edited, 0);

    db.stop_jobs();
    run(
        &mut admin,
        &[r#"UPDATE "Listing" SET status = 'active'"#.to_owned()],
    )
    .await;
    let stopped = recompute_rank_score_all_active(&db).await.unwrap_err();
    assert!(
        matches!(
            stopped,
            SweepError::Stopped {
                done: 0,
                touched: 0,
                ..
            }
        ),
        "{stopped}"
    );
}
