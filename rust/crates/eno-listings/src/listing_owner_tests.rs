//! The owner check, the counters and the publish funnel on real rows: `oracle/db.ts` of the unit ran the TypeScript on the same ones.

#![allow(clippy::unwrap_used)]

use eno_db::sqlx::{self, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use serde_json::{Value, json};
use uuid::Uuid;

use super::*;
use crate::listing_counters::{ListingCounter, bump_listing_counter, drop_listing_save};
use crate::publish_funnel::{record_publish_outcome, record_publish_outcomes};

/// `AREA_LISTINGS_4_DB="$(fleetdb area-listings-4)"`: it is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn rows_as_the_typescript() {
    let url = std::env::var("AREA_LISTINGS_4_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let seed = include_str!("../tests/fixtures/area-listings-4-seed.sql");
    for statement in seed.split(";\u{1e}\n").filter(|s| !s.trim().is_empty()) {
        sqlx::query(sqlx::AssertSqlSafe(statement.to_owned()))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let recorded: Value =
        serde_json::from_str(include_str!("../tests/fixtures/area-listings-4-db.json")).unwrap();

    for case in recorded["owners"].as_array().unwrap() {
        let me = case["me"].as_str().map(|s| Uuid::parse_str(s).unwrap());
        let id = case["id"].as_str().unwrap();
        let got = match check_listing_owner(&db, me, id).await.unwrap() {
            OwnerCheck::Ok {
                seller_id,
                profile_id,
            } => json!({"ok": true, "sellerId": seller_id, "profileId": profile_id.to_string()}),
            OwnerCheck::Refused { status, error } => {
                assert_eq!(serde_json::to_value(error).unwrap(), error.as_str());
                json!({"ok": false, "code": status, "error": error})
            }
        };
        assert_eq!(got, case["out"], "{case}");
    }

    for case in recorded["ops"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let ex = db.one_write();
        let n = match case["op"].as_str().unwrap() {
            "views" => bump_listing_counter(ex, id, ListingCounter::Views).await,
            "savedCount" => bump_listing_counter(ex, id, ListingCounter::SavedCount).await,
            "contactCount" => bump_listing_counter(ex, id, ListingCounter::ContactCount).await,
            _ => drop_listing_save(ex, id).await,
        }
        .unwrap();
        assert_eq!(json!(n), case["n"], "{case}");
        let rows: Vec<(String, i32, i32, i32, String)> = sqlx::query_as(
            r#"SELECT "id", "views", "savedCount", "contactCount", to_char("updatedAt", 'YYYY-MM-DD HH24:MI:SS.MS')
               FROM "Listing" WHERE "id" IN ('count', 'zero') ORDER BY "id""#,
        )
        .fetch_all(&mut admin)
        .await
        .unwrap();
        let rows: Vec<Value> = rows
            .into_iter()
            .map(|(id, views, saved, contact, at)| {
                json!({"id": id, "views": views, "savedCount": saved, "contactCount": contact, "at": at})
            })
            .collect();
        assert_eq!(json!(rows), case["rows"], "{case}");
    }

    record_publish_outcome(&db, "").await;
    record_publish_outcome(&db, "published").await;
    record_publish_outcome(&db, "published").await;
    record_publish_outcome(&db, "weird'code").await;
    record_publish_outcome(&db, &"y".repeat(60)).await;
    record_publish_outcomes(&db, &[]).await;
    record_publish_outcomes(&db, &[String::new(), String::new()]).await;
    let z = "z".repeat(41);
    let list = [
        "missing_field:photo",
        "",
        "published",
        "missing_field:photo",
        &z,
    ]
    .map(String::from);
    record_publish_outcomes(&db, &list).await;
    // A NUL is refused by Postgres: the whole statement is lost and nobody hears of it.
    record_publish_outcome(&db, "a\0b").await;
    record_publish_outcomes(&db, &["lost".to_owned(), "a\0b".to_owned()]).await;
    let rows: Vec<(String, i32)> =
        sqlx::query_as(r#"SELECT outcome, count FROM publish_funnel ORDER BY outcome COLLATE "C""#)
            .fetch_all(&mut admin)
            .await
            .unwrap();
    let rows: Vec<Value> = rows
        .into_iter()
        .map(|(outcome, count)| json!({"outcome": outcome, "count": count}))
        .collect();
    assert_eq!(json!(rows), recorded["funnel"]);
}
