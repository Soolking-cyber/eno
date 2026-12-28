#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;

/// The database tests of the unit in this crate share one database.
pub(crate) static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `SHARED_LIB_55_DB="$(fleetdb shared-lib-55)"`: it is emptied.
pub(crate) async fn empty_database() -> (Db, PgConnection) {
    let url = std::env::var("SHARED_LIB_55_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for sql in [
        r#"TRUNCATE "Listing", "Handle", "Brand", "Conversation", "Seller", "Profile", "Category" CASCADE"#,
        r#"INSERT INTO "Profile" (id, "unsubscribeToken", "updatedAt")
           SELECT ('00000000-0000-0000-0000-' || lpad(n::text, 12, '0'))::uuid, 't' || n, now() FROM generate_series(1, 12) n"#,
    ] {
        sqlx::query(sql).execute(&mut admin).await.unwrap();
    }
    (db, admin)
}

async fn shops(admin: &mut PgConnection, start: &Value) {
    for (sql, rows) in [
        (
            r#"INSERT INTO "Seller" (id, name, "bannerUrl", "bannerMobileUrl")
               SELECT id, name, "bannerUrl", "bannerMobileUrl" FROM jsonb_populate_recordset(NULL::"Seller", $1)"#,
            &start["sellers"],
        ),
        (
            r#"INSERT INTO "Handle" (handle, "sellerId", "profileId")
               SELECT handle, "sellerId", "profileId" FROM jsonb_populate_recordset(NULL::"Handle", $1)"#,
            &start["handles"],
        ),
        (
            r#"INSERT INTO "Brand" (id, slug, name, normalized) SELECT b, b, b, b FROM jsonb_array_elements_text($1) b"#,
            &start["brands"],
        ),
    ] {
        sqlx::query(sql)
            .bind(rows)
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

fn shown(shop: Option<Storefront>) -> Value {
    shop.map_or(Value::Null, |shop| {
        json!({ "sellerId": shop.seller_id, "handle": shop.handle, "name": shop.name,
                "bannerUrl": shop.banner_url, "bannerMobileUrl": shop.banner_mobile_url })
    })
}

/// `oracle/db.ts` of the unit asked the TypeScript on the same rows.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_shops_and_addresses_of_the_typescript() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = empty_database().await;
    let recorded = include_str!("../tests/fixtures/shared-lib-55-storefront.jsonl");
    let mut lines = recorded.lines();
    let start: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    shops(&mut admin, &start).await;
    let cx = |origin: Option<&str>| Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            origin.map(|origin| ("NEXT_PUBLIC_APP_URL".to_owned(), origin.to_owned())),
        )),
    };
    let address = |answer: Result<String, Error>| match answer {
        Ok(address) => json!(address),
        Err(Error::Other(_)) => json!({ "throws": true }),
        Err(error) => unreachable!("{error}"),
    };
    let mut count = 0;
    for line in lines {
        let (what, a, expected, _): (String, Vec<Value>, Value, u8) =
            serde_json::from_str(line).unwrap();
        let name = a[0].as_str().unwrap_or_default();
        let origin = a.get(1).and_then(Value::as_str);
        let got = match &*what {
            "handle" => shown(storefront_by_handle(&db, name).await.unwrap()),
            "label" => shown(storefront_by_label(&db, name).await.unwrap()),
            "canonical" => address(storefront_canonical(&db, name, origin.unwrap()).await),
            "canonicals" => {
                let names: Vec<String> = serde_json::from_value(a[0].clone()).unwrap();
                match storefront_canonicals(&db, &names, origin.unwrap()).await {
                    Ok(all) => json!(all.into_iter().collect::<Vec<_>>()),
                    Err(Error::Other(_)) => json!({ "throws": true }),
                    Err(error) => unreachable!("{error}"),
                }
            }
            "share" => address(shop_share_url(&cx(origin), name).await),
            _ => unreachable!("{what}"),
        };
        assert_eq!(got, expected, "{line}");
        count += 1;
    }
    assert!(count > 500, "{count}");
}

#[tokio::test]
async fn no_handle_asks_nothing() {
    let nowhere = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    let nowhere = Db::open(&nowhere).unwrap();
    let none = storefront_canonicals(&nowhere, &[], "https://eno.vn").await;
    assert!(none.unwrap().is_empty());
}
