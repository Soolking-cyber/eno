#![allow(clippy::unwrap_used)]

use std::sync::{Mutex, PoisonError};

use eno_db::{Db, DbError};
use serde_json::{Value, json};
use sqlx::{Postgres, QueryBuilder};

use super::*;
use crate::storefront::tests::{ONE_AT_A_TIME, empty_database};

/// The scope `scopedListingWhere` had in the recording, and the few conditions these pages use, as SQL.
struct Source {
    db: Db,
    takes: Mutex<Vec<i64>>,
}

fn text(value: &str) -> Scalar {
    Scalar::Text(value.to_owned())
}

impl Departures for Source {
    type Error = DbError;

    fn scope(
        &self,
        where_: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, DbError>> {
        let mut all = vec![
            where_,
            ListingWhere::Is(Column::SellerId, Test::NotIn(vec![text("desk")])),
        ];
        if !teachers {
            all.extend([ListingWhere::Is(
                Column::CategoryId,
                Test::Differs(text("people")),
            )]);
        }
        Box::pin(async { Ok(ListingWhere::And(all)) })
    }

    fn count(&self, where_: ListingWhere, take: i64) -> BoxFuture<'_, Result<i64, DbError>> {
        self.takes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend([take]);
        Box::pin(async move {
            let mut sql =
                QueryBuilder::new(r#"SELECT count(*) FROM (SELECT id FROM "Listing" WHERE "#);
            write(&mut sql, &where_);
            sql.push(" LIMIT ").push_bind(take).push(") counted");
            Ok(sql.build_query_scalar().fetch_one(&self.db).await?)
        })
    }
}

fn write(sql: &mut QueryBuilder<Postgres>, where_: &ListingWhere) {
    let mut all = |parts: &[ListingWhere], and: bool| {
        if and {
            sql.push("(true");
        } else {
            sql.push("(false");
        }
        for part in parts {
            if and {
                sql.push(" AND ");
            } else {
                sql.push(" OR ");
            }
            write(sql, part);
        }
        sql.push(")");
    };
    let (column, test) = match where_ {
        ListingWhere::And(parts) => return all(parts, true),
        ListingWhere::Or(parts) => return all(parts, false),
        ListingWhere::Is(column, test) => (column, test),
        other => unreachable!("{other:?}"),
    };
    match column {
        Column::Id => sql.push("id"),
        Column::Verified => sql.push("verified"),
        Column::Status => sql.push("status"),
        Column::SellerId => sql.push(r#""sellerId""#),
        Column::CategoryId => sql.push(r#""categoryId""#),
        Column::UpdatedAt => sql.push(r#""updatedAt""#),
        Column::SoldAt => sql.push(r#""soldAt""#),
        Column::TakenDownAt => sql.push(r#""takenDownAt""#),
        other => unreachable!("{other:?}"),
    };
    let texts = |values: &[Scalar]| -> Vec<String> {
        let values = values.iter().map(|value| match value {
            Scalar::Text(value) => value.clone(),
            other => unreachable!("{other:?}"),
        });
        values.collect()
    };
    match test {
        Test::Equals(Scalar::Flag(value)) => sql.push(" = ").push_bind(*value),
        Test::Equals(Scalar::Text(value)) => sql.push(" = ").push_bind(value.clone()),
        Test::Differs(Scalar::Text(value)) => sql.push(" <> ").push_bind(value.clone()),
        Test::Above(Scalar::Time(at)) => sql.push(" > ").push_bind(*at),
        Test::In(values) => sql.push(" = ANY(").push_bind(texts(values)).push(")"),
        Test::NotIn(values) => sql.push(" <> ALL(").push_bind(texts(values)).push(")"),
        other => unreachable!("{other:?}"),
    };
}

/// `oracle/db.ts` of the unit asked the TypeScript, its scope included, on the same rows.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_pages_are_stale() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = empty_database().await;
    let recorded = include_str!("../tests/fixtures/shared-lib-55-stale.jsonl");
    let mut lines = recorded.lines();
    let start: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let scope = json!([
        { "AND": [{ "status": "x" }, { "sellerId": { "notIn": ["desk"] } }, { "categoryId": { "not": "people" } }] },
        { "AND": [{ "status": "x" }, { "sellerId": { "notIn": ["desk"] } }] },
    ]);
    assert_eq!(start["scope"], scope);
    let now = start["now"].as_i64().unwrap();
    for sql in [
        r#"INSERT INTO "Category" (id, slug, name, "nameVi", icon, color) VALUES ('goods', 'goods', 'n', 'n', 'i', 'c'), ('people', 'teachers', 'n', 'n', 'i', 'c')"#,
        r#"INSERT INTO "Seller" (id, name) VALUES ('desk', 'n'), ('shop', 'n')"#,
    ] {
        sqlx::query(sql).execute(&mut admin).await.unwrap();
    }
    sqlx::query(
        r#"INSERT INTO "Listing" (id, title, description, price, location, city, images, "categoryId", "sellerId", verified, status, "updatedAt", "soldAt", "takenDownAt")
           SELECT r->>0, 't', 'd', 1, 'x', 'x', '[]', r->>3, r->>4, (r->>1)::boolean, r->>2,
                  $2 + (r->>5)::bigint * interval '1 ms', $2 + (r->>6)::bigint * interval '1 ms', $2 + (r->>7)::bigint * interval '1 ms'
           FROM jsonb_array_elements($1) r"#,
    )
    .bind(&start["rows"])
    .bind(DbTime::from_millis(now - 14 * 86_400_000).unwrap())
    .execute(&mut admin)
    .await
    .unwrap();
    let source = Source {
        db,
        takes: Mutex::default(),
    };
    type Case = (
        Option<Vec<String>>,
        Option<String>,
        i64,
        i64,
        i64,
        bool,
        bool,
        Vec<i64>,
    );
    let mut count = 0;
    for line in lines {
        let (ids, category, live, floor, later, teachers, expected, takes): Case =
            serde_json::from_str(line).unwrap();
        let where_ = match (ids, category) {
            (Some(ids), _) => {
                let ids = ids.into_iter().map(Scalar::Text).collect();
                ListingWhere::Is(Column::Id, Test::In(ids))
            }
            (None, Some(category)) => {
                ListingWhere::Is(Column::CategoryId, Test::Equals(Scalar::Text(category)))
            }
            (None, None) => ListingWhere::And(Vec::new()),
        };
        let got = stale_below_floor(&source, where_, live, floor, now + later, teachers).await;
        assert_eq!(got.unwrap(), expected, "{line}");
        assert_eq!(
            std::mem::take(&mut *source.takes.lock().unwrap()),
            takes,
            "{line}"
        );
        count += 1;
    }
    assert!(count > 850, "{count}");
}

struct Broken;

impl Departures for Broken {
    type Error = &'static str;

    fn scope(&self, _: ListingWhere, _: bool) -> BoxFuture<'_, Result<ListingWhere, &'static str>> {
        Box::pin(async { Err("no desk") })
    }

    fn count(&self, _: ListingWhere, _: i64) -> BoxFuture<'_, Result<i64, &'static str>> {
        unreachable!("counted without the scope")
    }
}

#[tokio::test]
async fn without_its_scope_nothing_is_counted() {
    let everything = || ListingWhere::And(Vec::new());
    let got = stale_below_floor(&Broken, everything(), 0, 1, 0, false).await;
    assert_eq!(got, Err("no desk"));
    // At its floor nothing is asked.
    let got = stale_below_floor(&Broken, everything(), 1, 1, 0, false).await;
    assert_eq!(got, Ok(false));
}
