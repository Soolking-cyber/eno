//! The plan of the category read on its first and tenth run, as sqlx sends it: a named, cached statement.

mod common;

use eno_db::{Db, DbConfig, PlanCache, RoleCheck};
use sqlx::Row;

const LIVE_INDEX: &str = "Listing_live_categoryId_rankScore_idx";
/// The feed's own predicate with every value bound, as the TypeScript app sends it.
const SQL: &str = r#"EXPLAIN (FORMAT TEXT) SELECT id FROM "Listing"
  WHERE verified = $1 AND status = $2 AND "categoryId" = $3 ORDER BY "rankScore" DESC LIMIT 24"#;

async fn plans(user: &str, mode: PlanCache) -> Vec<String> {
    let url = std::env::var("ENO_GATE_TEST_DB")
        .expect("run scripts/db-gate/test.sh")
        .replacen("postgres@", &format!("{user}@"), 1);
    let config = DbConfig::new(&url)
        .expect("url")
        .max_connections(1)
        .expect("size")
        .role_check(RoleCheck::Off)
        .plan_cache(mode);
    let db = Db::connect(&config).await.expect("connect");
    let category: String =
        sqlx::query_scalar(r#"SELECT id FROM "Category" WHERE slug = 'electronics'"#)
            .fetch_one(db.pool())
            .await
            .expect("category");
    let mut out = Vec::new();
    for _ in 0..10 {
        let rows = sqlx::query(SQL)
            .bind(true)
            .bind("active")
            .bind(&category)
            .fetch_all(db.pool())
            .await
            .expect("explain");
        out.push(
            rows.iter()
                .map(|r| r.get::<String, _>(0))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    out
}

#[tokio::test]
async fn the_partial_index_is_used_on_the_tenth_run() {
    let plans = plans("eno_rust_bench", PlanCache::ForceCustom).await;
    assert!(plans[0].contains(LIVE_INDEX), "{}", plans[0]);
    assert!(plans[9].contains(LIVE_INDEX), "{}", plans[9]);
}

/// Row security with `USING (true)` must cost nothing: the same plan as the login that bypasses it.
#[tokio::test]
async fn the_policy_leaves_the_plan_alone() {
    let bypass = plans("postgres", PlanCache::ForceCustom).await;
    let limited = plans("eno_rust_bench", PlanCache::ForceCustom).await;
    assert_eq!(bypass[0], limited[0]);
}

/// What the setting guards against, and proof that the check above can fail: planned without the values, the statement
/// cannot use the partial index.
#[tokio::test]
async fn a_generic_plan_loses_the_partial_index() {
    let mut db = common::owner().await;
    sqlx::query("SET plan_cache_mode = force_generic_plan")
        .execute(&mut db)
        .await
        .expect("set");
    let rows = sqlx::query(SQL)
        .bind(true)
        .bind("active")
        .bind("none")
        .fetch_all(&mut db)
        .await
        .expect("explain");
    let plan = rows
        .iter()
        .map(|r| r.get::<String, _>(0))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!plan.contains("Listing_live_"), "{plan}");
}
