//! The recorded TypeScript answers: the pure ones (`oracle/pure.ts`) and the reads over the seeded database (`oracle/db.ts`).
#![allow(clippy::unwrap_used)]

use eno_base::edition::{Edition, EditionConfig};
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;
use crate::secondhand_showcase::tests::{cases, js};

fn time(v: &Value) -> Option<DbTime> {
    let ms = js_compat::date::parse(v.as_str()?).unwrap();
    DbTime::from_millis(ms as i64)
}

fn int(v: &Value) -> Option<i32> {
    v.as_i64().map(|n| i32::try_from(n).unwrap())
}

#[test]
fn a_bucket_is_named_alike() {
    for (_, args, want) in cases(&["bucket"]) {
        let got = response_bucket(
            int(&args[0]),
            args[1].as_str(),
            args[2].as_bool().unwrap(),
            args[3].as_i64().unwrap(),
        );
        assert_eq!(js(&got), want["ok"], "{args}");
    }
}

#[test]
fn the_metrics_of_a_seller_are_alike() {
    for (_, args, want) in cases(&["metrics"]) {
        let s = &args[0];
        let seller = MetricsSeller {
            response_rate: int(&s["rate"]),
            response_time: s["time"].as_str().map(str::to_owned),
            response_metric_at: time(&s["at"]),
            member_since: time(&s["since"]).unwrap(),
            review_count: int(&s["reviews"]).unwrap(),
            rating: s["rating"].as_f64().unwrap(),
            trust_score: int(&s["score"]).unwrap(),
            trust_tier: s["tier"].as_str().unwrap().to_owned(),
            last_seen_at: time(&s["seen"]),
        };
        let got = seller_metrics(&seller, s["convos"].as_i64().unwrap());
        assert_eq!(js(&got), want["ok"], "{args}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_cards_are_type_scripts() {
    let _one = DATABASE.lock().await;
    let db = seeded().await;
    let config = desk();
    let scope = EditionScope::new(db.clone(), &config);
    for (_, args, want) in recorded(&["cards"]) {
        let current = recorded(&["shelf"])
            .into_iter()
            .find(|(_, a, _)| a[1] == args[1] && !a[3].is_null())
            .unwrap()
            .1;
        let cards = same_seller_listings(
            &db,
            &scope,
            None,
            DbTime::now(),
            args[0].as_str().unwrap(),
            args[1].as_str().unwrap(),
            usize::try_from(args[2].as_u64().unwrap()).unwrap(),
            time(&current[3]),
        )
        .await
        .unwrap();
        assert_eq!(js(&cards), want, "{args}");
    }
}

fn desk() -> EditionConfig {
    EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: vec!["desk@example.test".to_owned()],
        allowed_emails: Vec::new(),
        trip_emails: Vec::new(),
        visa_emails: Vec::new(),
    }
}

/// The tests of this unit that need the database share it.
pub(crate) static DATABASE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The database of `fleetdb shared-lib-50`, freshly seeded.
pub(crate) async fn seeded() -> Db {
    let url = std::env::var("SHARED_LIB_50_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    // Columns a run that stopped half way may have left dropped.
    for sql in [
        r#"ALTER TABLE "Review" ADD COLUMN IF NOT EXISTS basis text"#,
        r#"ALTER TABLE "Review" ADD COLUMN IF NOT EXISTS "conversationId" text"#,
        r#"ALTER TABLE "Review" ADD COLUMN IF NOT EXISTS "authorProfileId" uuid"#,
    ] {
        sqlx::query(sql).execute(&mut admin).await.unwrap();
    }
    sqlx::raw_sql(include_str!("../tests/fixtures/shared-lib-50-seed.sql"))
        .execute(&mut admin)
        .await
        .unwrap();
    Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

/// The recorded lines of the database run with one of these names.
pub(crate) fn recorded(names: &[&str]) -> Vec<(String, Value, Value)> {
    let found: Vec<_> = include_str!("../tests/fixtures/shared-lib-50-db.jsonl")
        .lines()
        .map(|line| serde_json::from_str::<(String, Value, Value)>(line).unwrap())
        .filter(|(name, _, _)| names.contains(&name.as_str()))
        .collect();
    assert!(!found.is_empty(), "no lines of {names:?}");
    found
}

async fn reviews_match(db: &Db, names: &[&str]) -> usize {
    let lines = recorded(names);
    for (_, args, want) in &lines {
        let gates = Gates::parse(args[0].as_str().unwrap());
        let take = usize::try_from(args[2].as_u64().unwrap()).unwrap();
        let known = args[3]
            .as_object()
            .map(|k| (int(&k["total"]).unwrap(), k["avg"].as_f64().unwrap()));
        let got = top_seller_reviews(db, &gates, args[1].as_str().unwrap(), take, known)
            .await
            .unwrap();
        assert_eq!(js(&got), *want, "{args}");
    }
    lines.len()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_reads_answer_as_type_script_does() {
    let _one = DATABASE.lock().await;
    let db = seeded().await;
    let config = desk();
    let scope = EditionScope::new(db.clone(), &config);
    let mut compared = reviews_match(&db, &["reviews"]).await;

    let narrowed = scope.scoped_listing(None, false).await.unwrap();
    for (_, args, want) in recorded(&["shelf"]) {
        let take = usize::try_from(args[2].as_u64().unwrap()).unwrap();
        let seller = args[0].as_str().unwrap();
        let exclude = args[1].as_str().unwrap();
        let rows = shelf_rows(&db, &narrowed, seller, exclude, take, time(&args[3]))
            .await
            .unwrap();
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(json!(ids), want, "{args}");
        compared += 1;
    }

    // Databases without the later columns.
    let url = std::env::var("SHARED_LIB_50_DB").unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::query(r#"ALTER TABLE "Review" DROP COLUMN basis"#)
        .execute(&mut admin)
        .await
        .unwrap();
    compared += reviews_match(&db, &["nobasis"]).await;
    sqlx::query(
        r#"ALTER TABLE "Review" DROP COLUMN "conversationId", DROP COLUMN "authorProfileId""#,
    )
    .execute(&mut admin)
    .await
    .unwrap();
    compared += reviews_match(&db, &["legacy"]).await;
    println!("{compared} database cases");
}
