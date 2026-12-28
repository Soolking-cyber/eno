//! `getListingAnalytics` and `rollupListingDailyStats` ran on the same rows (`w/shared-lib-26/oracle/db.ts`).
#![allow(clippy::unwrap_used)]

use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use js_compat::json::stringify;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;

/// Expected days from `w/shared-lib-26/oracle/days.ts`; the last four are the deliberate difference, Bun reads them as 5 January 2026.
#[test]
fn reads_days() {
    let day = |text: &str| parse_day(Some(text)).map(iso_day);
    for (text, want) in [
        ("2026-01-05", "2026-01-05"),
        ("2026-02-30", "2026-03-02"),
        ("2026", "2026-01-01"),
        ("2026-01", "2026-01-01"),
        ("+002026-01-05", "2026-01-05"),
    ] {
        assert_eq!(day(text).as_deref(), Some(want), "{text}");
    }
    for text in [
        "",
        "2026-1-5",
        "2026/01/05",
        "Jan 5 2026",
        "2026-01-05 ",
        "2026-13-01",
        "20260105",
        "today",
        "12",
        "2026-01-05\0",
        "2026-01-05 (",
        "2026-01-05 12:00 (",
        "Jan 5 2026 (",
    ] {
        assert_eq!(day(text), None, "{text:?}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_figures_as_typescript() {
    let url = std::env::var("SHARED_LIB_26_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let file: Value = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib-26-analytics-db.json"
    ))
    .unwrap();
    for sql in file["seed"].as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
    }

    let today = file["now"].as_i64().unwrap().div_euclid(DAY_MS);
    for case in file["cases"].as_array().unwrap() {
        let given = |name: &str| case[1][name].as_str().map(str::to_owned);
        let opts = AnalyticsOpts {
            from: given("from"),
            to: given("to"),
            limit: given("limit"),
            cursor: given("cursor"),
        };
        let seller = case[0].as_str().unwrap();
        let got = match analytics_on(&db, seller, &opts, today).await.unwrap() {
            Ok(reply) => stringify(&reply).unwrap(),
            Err(_) => stringify(
                &json!({ "error": { "code": InvalidRange::CODE, "message": InvalidRange::MESSAGE } }),
            )
            .unwrap(),
        };
        let want = match &case[2] {
            Value::String(sha) => {
                let hex: String = Sha256::digest(&got)
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect();
                assert_eq!(&hex, sha, "{} {got}", case[1]);
                continue;
            }
            value => stringify(value).unwrap(),
        };
        assert_eq!(got, want, "{}", case[1]);
    }

    // The year 0: TypeScript sends Postgres a date it cannot read, and fails.
    let opts = AnalyticsOpts {
        to: Some("0001-01-01".to_owned()),
        ..AnalyticsOpts::default()
    };
    let early = analytics_on(&db, "s1", &opts, today).await.unwrap();
    assert_eq!(early.unwrap().range.from, "0000-12-02");
    let today = get_listing_analytics(&db, "s1", AnalyticsOpts::default()).await;
    assert!(today.unwrap().is_ok());

    let mut rolled = vec![rollup_listing_daily_stats(&db).await.unwrap()];
    let later = r#"UPDATE "Listing" SET views = views + 3, "contactCount" = "contactCount" + 1 WHERE id < 'a12'"#;
    sqlx::raw_sql(later).execute(&mut admin).await.unwrap();
    rolled.push(rollup_listing_daily_stats(&db).await.unwrap());
    assert_eq!(json!(rolled), file["rolled"]);
    let rows: Vec<(String, i32, i32)> = sqlx::query_as(
        r#"SELECT "listingId", views, leads FROM "ListingDailyStat" WHERE day = CURRENT_DATE ORDER BY "listingId""#,
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    let rows: Vec<Value> = rows
        .into_iter()
        .map(|(id, views, leads)| json!({ "listingId": id, "views": views, "leads": leads }))
        .collect();
    assert_eq!(Value::from(rows), file["rows"]);
}
