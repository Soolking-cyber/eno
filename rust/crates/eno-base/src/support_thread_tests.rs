#![allow(clippy::unwrap_used)]

use std::collections::HashSet;

use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;

/// `SHARED_LIB_55_DB="$(fleetdb shared-lib-55)"`: it is emptied.
async fn start() -> (Db, PgConnection, String) {
    let url = std::env::var("SHARED_LIB_55_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for sql in [
        r#"TRUNCATE "Listing", "Conversation", "Seller", "Profile", "Category" CASCADE"#,
        r#"INSERT INTO "Profile" (id, "unsubscribeToken", "updatedAt")
           SELECT ('00000000-0000-0000-0000-' || lpad(n::text, 12, '0'))::uuid, 't' || n, now() FROM generate_series(1, 4) n"#,
        r#"INSERT INTO "Seller" (id, name) VALUES ('eno-support-desk', 'n'), ('eno-support-desk-forum', 'n'), ('rentals', 'n'), ('other', 'n')"#,
        r#"INSERT INTO "Category" (id, slug, name, "nameVi", icon, color) VALUES ('c', 'c', 'n', 'n', 'i', 'c')"#,
        r#"INSERT INTO "Listing" (id, title, description, price, location, city, images, "categoryId", "sellerId", "updatedAt")
           VALUES ('l1', 't', 'd', 1, 'x', 'x', '[]', 'c', 'rentals', now())"#,
        r#"INSERT INTO "Conversation" (id, "buyerProfileId", "sellerId", "listingId", "sellerProfileId", "buyerUnread", "sellerUnread", "lastMessageAt", "createdAt")
           VALUES ('about-a-listing', '00000000-0000-0000-0000-000000000001', 'rentals', 'l1', '00000000-0000-0000-0000-000000000004', 2, 3, '2026-01-01', '2026-01-01')"#,
    ] {
        sqlx::query(sql).execute(&mut admin).await.unwrap();
    }
    (db, admin, url)
}

fn person(n: &Value) -> Uuid {
    Uuid::from_u128(u128::from_str_radix(&n.to_string(), 16).unwrap())
}

/// `oracle/db.ts` of the unit did the same with the TypeScript; afterwards the two tables are equal.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn opens_and_finds_the_threads_of_the_typescript() {
    let (db, mut admin, url) = start().await;
    let recorded = include_str!("../tests/fixtures/shared-lib-55-threads.jsonl");
    let lines: Vec<Value> = recorded
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut order: Vec<String> = Vec::new();
    let place = |order: &[String], id: &str| order.iter().position(|known| known == id);
    let steps = lines.iter().filter(|line| line.get("step").is_some());
    for line in steps {
        let step = &line["step"];
        let buyer = person(&step[1]);
        let refused = step[0] == "refused";
        if refused {
            // An index that refuses the row, and no thread to find afterwards.
            sqlx::query(r#"CREATE UNIQUE INDEX unit_55 ON "Conversation" ("sellerId") WHERE "sellerId" = 'eno-support-desk-forum'"#)
                .execute(&mut admin).await.unwrap();
        }
        let got = match step[2].as_str() {
            None => get_or_create_support_thread(&db, buyer).await,
            Some(seller) => {
                get_or_create_listingless_thread(&db, buyer, seller, person(&step[3])).await
            }
        };
        if refused {
            sqlx::query("DROP INDEX unit_55")
                .execute(&mut admin)
                .await
                .unwrap();
        }
        let got = match got {
            Ok(thread) => {
                if thread.created {
                    assert!(thread.id.len() == 25 && thread.id.starts_with('c'));
                    order.push(thread.id.clone());
                }
                json!({ "thread": place(&order, &thread.id), "created": thread.created })
            }
            Err(error) => json!({ "error": match error.kind() {
                DbErrorKind::ForeignKeyViolation => "P2003",
                DbErrorKind::UniqueViolation => "P2002",
                _ => unreachable!("{error}"),
            } }),
        };
        assert_eq!(got, line["answer"], "{step}");
    }

    type Row = (
        String,
        String,
        Uuid,
        Option<Uuid>,
        Option<String>,
        i32,
        i32,
        bool,
        bool,
        bool,
    );
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT id, "sellerId", "buyerProfileId", "sellerProfileId", "listingId", "buyerUnread", "sellerUnread", "createdAt" = "lastMessageAt",
                  num_nulls("lastMessageText", "buyerDeletedAt"::text, "sellerDeletedAt"::text) = 3,
                  id = 'about-a-listing' OR abs(extract(epoch FROM (now() AT TIME ZONE 'UTC') - "createdAt")) < 60
           FROM "Conversation" ORDER BY "sellerId", "buyerProfileId", "listingId""#,
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    let left: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            assert!(r.8 && r.9);
            let thread = place(&order, &r.0).map_or(json!(-1), |at| json!(at));
            json!({ "thread": thread, "sellerId": r.1, "buyer": r.2, "sellerProfile": r.3, "listing": r.4,
                    "unread": [r.5, r.6], "sameTime": r.7, "rest": [null, null, null] })
        })
        .collect();
    let expected = lines.iter().find_map(|line| line.get("left")).unwrap();
    assert_eq!(&json!(left), expected);

    // Many taps at once.
    let expected = lines.iter().find_map(|line| line.get("race")).unwrap();
    let taps: Vec<_> = (0..12)
        .map(|_| {
            let db = db.clone();
            tokio::spawn(async move { get_or_create_support_thread(&db, Uuid::from_u128(3)).await })
        })
        .collect();
    let (mut created, mut ids) = (0, HashSet::new());
    for tap in taps {
        let thread = tap.await.unwrap().unwrap();
        created += usize::from(thread.created);
        ids.insert(thread.id);
    }
    assert_eq!(&json!({ "created": created, "ids": ids.len() }), expected);

    // The other tap has written its row and not yet saved it: this one waits, is refused, and takes the other's thread.
    let mut other = PgConnection::connect(&url).await.unwrap();
    let mut first = other.begin().await.unwrap();
    sqlx::query(r#"INSERT INTO "Conversation" (id, "buyerProfileId", "sellerId") VALUES ('first', $1, 'rentals')"#)
        .bind(Uuid::from_u128(3))
        .execute(&mut *first)
        .await
        .unwrap();
    let second = {
        let db = db.clone();
        tokio::spawn(async move {
            let (buyer, answers) = (Uuid::from_u128(3), Uuid::from_u128(4));
            get_or_create_listingless_thread(&db, buyer, "rentals", answers).await
        })
    };
    let mut tries = 0;
    while sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap()
        == 0
    {
        tries += 1;
        assert!(tries < 1000, "the second tap never waited");
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    first.commit().await.unwrap();
    let second = second.await.unwrap().unwrap();
    assert_eq!((&*second.id, second.created), ("first", false));
    let answers: Option<Uuid> =
        sqlx::query_scalar(r#"SELECT "sellerProfileId" FROM "Conversation" WHERE id = 'first'"#)
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert_eq!(answers, Some(Uuid::from_u128(4)));
}
