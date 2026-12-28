#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Expected values are what the TypeScript answered (`w/gap-lib-2/oracle/x.ts`).

use eno_base::edition::{Edition, EditionConfig};
use eno_db::{DbConfig, RoleCheck, sqlx};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

fn texts(value: &Value) -> Vec<String> {
    serde_json::from_value(value.clone()).unwrap()
}

#[test]
fn only_a_district_filter_is_written() {
    let mut sql = QueryBuilder::<Postgres>::new("");
    let price = ListingWhere::Is(Column::Price, Test::Null);
    assert!(push_district(&mut sql, &price).is_err());
    let slugs = ListingWhere::CategorySlug(Vec::new());
    assert!(push_district(&mut sql, &slugs).is_err());
    let other = ListingWhere::Is(Column::District, Test::NotNull);
    assert!(push_district(&mut sql, &other).is_err());
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_floor_as_type_script() {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(2)")
        .execute(&mut admin)
        .await
        .unwrap();
    let seed = include_str!("../tests/fixtures/gap-lib-2-seed.sql");
    sqlx::raw_sql(AssertSqlSafe(seed))
        .execute(&mut admin)
        .await
        .unwrap();
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut config = EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: vec!["desk@example.test".to_owned()],
        allowed_emails: Vec::new(),
        visa_emails: Vec::new(),
        trip_emails: Vec::new(),
    };
    let scope = EditionScope::new(db.clone(), &config);
    let dirs = DistrictDirectory::new(db.clone(), scope.clone());

    let mut checked = 0;
    for line in include_str!("../tests/fixtures/gap-lib-2-floor.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let gone = case[0] == "nocategory";
        let (asked, want) = if gone {
            (&case[1], &case[2])
        } else {
            (&case[0], &case[1])
        };
        let slug = if gone { "gone" } else { "rentals" };
        sqlx::query(r#"UPDATE "Category" SET slug = $1 WHERE id = 'r'"#)
            .bind(slug)
            .execute(&mut admin)
            .await
            .unwrap();
        let got =
            rental_districts_below_floor(&db, &scope, None, &dirs, texts(asked), "test").await;
        assert_eq!(got, texts(want), "{line}");
        checked += 1;
    }
    assert_eq!(checked, 7);

    // Fails closed: with no desk every slug comes back, those over the floor too.
    sqlx::query(r#"UPDATE "Category" SET slug = 'rentals' WHERE id = 'r'"#)
        .execute(&mut admin)
        .await
        .unwrap();
    let asked = || vec!["d1".to_owned(), "d2".to_owned(), "d1".to_owned()];
    let got = rental_districts_below_floor(&db, &scope, None, &dirs, asked(), "test").await;
    assert_eq!(got, ["d2"]);
    config.hidden_desk_emails = vec!["nobody@example.test".to_owned()];
    let refusing = EditionScope::new(db.clone(), &config);
    let got = rental_districts_below_floor(&db, &refusing, None, &dirs, asked(), "test").await;
    assert_eq!(got, ["d1", "d2"]);
}
