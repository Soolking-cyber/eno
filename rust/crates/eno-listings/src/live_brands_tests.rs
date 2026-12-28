//! Against what `oracle/brands.ts` recorded from the TypeScript.
#![allow(clippy::unwrap_used)]

use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use serde_json::{Value, json};

use super::*;

const KEPT: &str = include_str!("../tests/fixtures/shared-lib-28-brands.jsonl");

#[derive(Deserialize)]
struct Brand {
    slug: String,
    name: String,
}

impl HasSlugName for Brand {
    fn slug(&self) -> &str {
        &self.slug
    }
    fn name(&self) -> &str {
        &self.name
    }
}

/// The lines that have `part`.
fn cases(part: &str) -> Vec<Value> {
    let full = std::env::var("SHARED_LIB_28_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/brands.jsonl")).unwrap());
    let lines = full.as_deref().unwrap_or(KEPT).lines();
    let all = lines.map(|line| serde_json::from_str::<Value>(line).unwrap());
    all.filter(|case| case.get(part).is_some()).collect()
}

#[test]
fn listed_as_typescript() {
    let cases = cases("listed");
    assert!(cases.len() > 10);
    for case in cases {
        let brands: Vec<Brand> = serde_json::from_value(case["brands"].clone()).unwrap();
        let live = serde_json::from_value(case["counts"].clone()).unwrap();
        let listed = listed_brands(&brands, &live);
        let got: Vec<Value> = listed.iter().map(|(b, n)| json!([b.slug, n])).collect();
        assert_eq!(json!(got), case["listed"], "{}", case["brands"]);
    }
}

async fn put(admin: &mut PgConnection, seed: &Value) {
    let sql = r#"TRUNCATE "Listing", "Seller", "Profile", "Category" CASCADE"#;
    sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    for (table, rows) in seed.as_object().unwrap() {
        for row in rows.as_array().unwrap() {
            let names = row.as_object().unwrap().keys();
            let columns = names
                .map(|c| format!("\"{c}\""))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_record(NULL::"{table}", $1)"#
            );
            let done = sqlx::query(AssertSqlSafe(sql)).bind(row);
            done.execute(&mut *admin).await.unwrap();
        }
    }
}

/// `ENO_SHARED_LIB_28_DB="$(fleetdb shared-lib-28)"`: a throwaway database with the site's tables, four of which are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn counted_as_typescript_and_kept_for_a_minute() {
    let url = std::env::var("ENO_SHARED_LIB_28_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = EditionConfig::from_env(|name| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.test".to_owned()),
        _ => None,
    });
    let config = config.unwrap();
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let new = || LiveBrands::new(db.clone(), EditionScope::new(db.clone(), &config));
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let cases = cases("live");
    assert!(cases.len() > 10);
    for case in &cases {
        put(&mut admin, &case["seed"]).await;
        let live = new().live_brand_counts().await;
        let got = live.map_or(json!("error"), |live| json!(*live));
        assert_eq!(got, case["live"], "{}", case["seed"]);
    }

    let some = cases
        .iter()
        .find(|case| case["live"]["honda"].is_i64())
        .unwrap();
    put(&mut admin, &some["seed"]).await;
    let brands = new();
    let (a, b) = tokio::join!(brands.live_brand_counts(), brands.live_brand_counts());
    let (a, b) = (a.unwrap(), b.unwrap());
    assert!(Arc::ptr_eq(&a, &b), "two callers, one read");
    let sql = r#"UPDATE "Listing" SET "brandSlug" = NULL"#;
    sqlx::query(sql).execute(&mut admin).await.unwrap();
    assert!(Arc::ptr_eq(&a, &brands.live_brand_counts().await.unwrap()));
    // The minute counts from the start of the read.
    let old = Instant::now().checked_sub(TTL).unwrap();
    brands.memo().as_mut().unwrap().started = old;
    assert!(brands.live_brand_counts().await.unwrap().is_empty());

    // A failure is told and not kept.
    let failing = new();
    sqlx::raw_sql(r#"ALTER TABLE "Listing" RENAME TO "ListingAway""#)
        .execute(&mut admin)
        .await
        .unwrap();
    let failed = failing.live_brand_counts().await;
    sqlx::raw_sql(r#"ALTER TABLE "ListingAway" RENAME TO "Listing""#)
        .execute(&mut admin)
        .await
        .unwrap();
    assert!(failed.is_err());
    assert!(failing.live_brand_counts().await.is_ok());
}
