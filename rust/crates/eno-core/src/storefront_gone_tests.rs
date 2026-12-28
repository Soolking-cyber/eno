#![allow(clippy::unwrap_used)]

use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use sqlx::{Connection, PgConnection};

use super::*;

/// What `oracle/db.ts` of the unit recorded for one shop.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shop {
    id: String,
    owner_id: Option<Uuid>,
    listings: Vec<(bool, String)>,
    /// The listings `publicListingWhere` finds.
    open: Vec<bool>,
    /// `isPublicListing` of each.
    row_open: Vec<bool>,
    /// `liveStorefrontWhere` finds the shop.
    live: bool,
    /// `[knownPublic, gone, queries]`
    answers: Vec<(u64, bool, u8)>,
}

fn recorded() -> Vec<Shop> {
    include_str!("../tests/fixtures/shared-lib-55-gone.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn the_rule_without_a_database() {
    for shop in recorded() {
        let open: Vec<bool> = shop
            .listings
            .iter()
            .map(|(verified, status)| is_public_listing(*verified, status))
            .collect();
        assert_eq!(open, shop.row_open, "{}", shop.id);
        assert_eq!(open, shop.open, "{}", shop.id);
        let public = open.contains(&true);
        let gone = storefront_is_gone(shop.owner_id.is_some(), public, !open.is_empty());
        assert_eq!(gone, shop.answers[0].1, "{}", shop.id);
        assert!(shop.id == "nobody" || gone != shop.live, "{}", shop.id);
    }
    // The condition written as SQL names the same statuses.
    let statuses = PUBLIC_LISTING_STATUSES.map(|status| format!("'{status}'"));
    let named = format!("status IN ({})", statuses.join(", "));
    assert!(live_storefront_sql!().contains(&named));
    assert_eq!(
        public_listing_where(),
        ListingWhere::And(vec![
            ListingWhere::Is(Column::Verified, Test::Equals(Scalar::Flag(true))),
            ListingWhere::Is(
                Column::Status,
                Test::In(vec![
                    Scalar::Text("active".into()),
                    Scalar::Text("sold".into())
                ])
            ),
        ])
    );
}

/// `SHARED_LIB_55_DB="$(fleetdb shared-lib-55)"`: it is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_shops_are_gone() {
    let url = std::env::var("SHARED_LIB_55_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for sql in [
        r#"TRUNCATE "Listing", "Conversation", "Seller", "Profile", "Category" CASCADE"#,
        r#"INSERT INTO "Category" (id, slug, name, "nameVi", icon, color) VALUES ('c', 'c', 'n', 'n', 'i', 'c')"#,
        r#"INSERT INTO "Profile" (id, "unsubscribeToken", "updatedAt")
           SELECT ('00000000-0000-0000-0000-' || lpad(n::text, 12, '0'))::uuid, 't' || n, now() FROM generate_series(1, 2) n"#,
    ] {
        sqlx::query(sql).execute(&mut admin).await.unwrap();
    }
    let shops = recorded();
    for shop in shops.iter().filter(|shop| shop.id != "nobody") {
        sqlx::query(r#"INSERT INTO "Seller" (id, name, "ownerId") VALUES ($1, 'n', $2)"#)
            .bind(&shop.id)
            .bind(shop.owner_id)
            .execute(&mut admin)
            .await
            .unwrap();
        for (n, (verified, status)) in shop.listings.iter().enumerate() {
            sqlx::query(
                r#"INSERT INTO "Listing" (id, title, description, price, location, city, images, "categoryId", "sellerId", "updatedAt", verified, status)
                   VALUES ($1, 't', 'd', 1, 'x', 'x', '[]', 'c', $2, now(), $3, $4)"#,
            )
            .bind(format!("{}-{n}", shop.id))
            .bind(&shop.id)
            .bind(verified)
            .bind(status)
            .execute(&mut admin)
            .await
            .unwrap();
        }
    }
    let live: Vec<String> = sqlx::query_scalar(concat!(
        r#"SELECT s.id FROM "Seller" s WHERE "#,
        live_storefront_sql!()
    ))
    .fetch_all(&db)
    .await
    .unwrap();
    // Where nothing may be asked, a database that is not there must not matter.
    let nowhere = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    let nowhere = Db::open(&nowhere).unwrap();
    for shop in &shops {
        assert_eq!(live.contains(&shop.id), shop.live, "{}", shop.id);
        for (known, gone, queries) in &shop.answers {
            let db = if *queries == 0 { &nowhere } else { &db };
            let got = is_storefront_gone(db, &shop.id, shop.owner_id, *known).await;
            assert_eq!(got.unwrap(), *gone, "{} {known}", shop.id);
        }
    }
}
