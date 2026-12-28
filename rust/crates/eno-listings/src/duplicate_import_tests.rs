#![allow(clippy::unwrap_used)]

use eno_base::{edition::EditionConfig, thin_import::MIN_IMPORT_DESCRIPTION_CHARS};
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

/// `w/shared-lib-11/oracle/db.ts` recorded it: people, descriptions as `[part, times]`, listings, the kept ids, then a line for each listing.
const IMPORT: &str = include_str!("../tests/fixtures/shared-lib-11-import.jsonl");

async fn put(admin: &mut PgConnection, table: &str, rows: &Value) {
    let first = rows[0].as_object().unwrap();
    let columns: Vec<String> = first.keys().map(|key| format!("\"{key}\"")).collect();
    let columns = columns.join(", ");
    let sql = format!(
        r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_recordset(NULL::"{table}", $1::jsonb)"#
    );
    sqlx::query(AssertSqlSafe(sql))
        .bind(rows.to_string())
        .execute(&mut *admin)
        .await
        .unwrap();
}

/// `DUPLICATE_IMPORT_DB="$(fleetdb shared-lib-11)"`; the tables it uses are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_duplicates_as_typescript() {
    let url = std::env::var("DUPLICATE_IMPORT_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut lines = IMPORT
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    sqlx::raw_sql(r#"TRUNCATE "Listing", "Seller", "Profile", "Category" CASCADE"#)
        .execute(&mut admin)
        .await
        .unwrap();
    for (table, rows) in lines.next().unwrap().as_object().unwrap() {
        put(&mut admin, table, rows).await;
    }
    let text = |v: &Value| match v[2].as_str() {
        Some(whole) => whole.to_owned(),
        None => {
            let times = usize::try_from(v[1].as_u64().unwrap()).unwrap();
            v[0].as_str().unwrap().repeat(times)
        }
    };
    let texts: Vec<String> = lines
        .next()
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(text)
        .collect();
    let listing = |r: &Value| {
        let description = &texts[usize::try_from(r[4].as_u64().unwrap()).unwrap()];
        json!({
            "id": r[0], "sellerId": r[1], "title": r[2], "price": r[3], "description": description, "externalId": r[5],
            "affiliateUrl": r[6], "createdAt": r[7], "verified": r[8], "status": r[9], "categoryId": r[10],
            "location": "x", "city": "x", "images": "[]", "updatedAt": "2026-01-01",
        })
    };
    let listings: Value = lines
        .next()
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(listing)
        .collect();
    put(&mut admin, "Listing", &listings).await;

    let kept: Vec<String> = serde_json::from_value(lines.next().unwrap()).unwrap();
    let mut got: Vec<String> = sqlx::query_scalar(KEPT_IMPORTS_SQL)
        .bind(MIN_IMPORT_DESCRIPTION_CHARS as i64)
        .fetch_all(&db)
        .await
        .unwrap();
    got.sort();
    assert_eq!(got, kept);

    let edition = EditionConfig::from_env(|key| match key {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "VISA_SHOP_OWNER_EMAIL" | "TRIP_DESK_OWNER_EMAIL" => Some("desk@example.test".to_owned()),
        _ => None,
    })
    .unwrap();
    let scope = EditionScope::new(db.clone(), &edition);
    let (mut cases, mut found) = (0, 0);
    for line in lines {
        let (id, want): (String, bool) = serde_json::from_value(line).unwrap();
        let (seller_id, external_id, title, price, description, created_at) = sqlx::query_as(
            r#"SELECT "sellerId", "externalId", title, price, description, "createdAt" FROM "Listing" WHERE id = $1"#,
        )
        .bind(&id)
        .fetch_one(&db)
        .await
        .unwrap();
        let row = DuplicateImportRow {
            id,
            seller_id,
            external_id,
            title,
            price,
            description,
            created_at,
        };
        let got = is_duplicate_import(&db, &scope, None, &row).await.unwrap();
        assert_eq!(got, want, "{}", row.id);
        cases += 1;
        found += usize::from(want);
    }
    assert_eq!((cases, found), (289, 90));

    // No desk: refused, except for what is no import, which asks nothing.
    sqlx::raw_sql(r#"UPDATE "Seller" SET "ownerId" = NULL"#)
        .execute(&mut admin)
        .await
        .unwrap();
    let mut row = DuplicateImportRow {
        id: "new".to_owned(),
        seller_id: "import".to_owned(),
        external_id: Some("x".to_owned()),
        title: "Villa".to_owned(),
        price: 1.0,
        description: String::new(),
        created_at: DbTime::now(),
    };
    let refused = is_duplicate_import(&db, &scope, None, &row).await;
    assert!(matches!(refused, Err(ScopeError::Desk(_))));
    for id in [None, Some("fb:123".to_owned())] {
        row.external_id = id;
        let answer = is_duplicate_import(&db, &scope, None, &row).await;
        assert!(!answer.unwrap());
    }
}
