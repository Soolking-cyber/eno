#![allow(clippy::unwrap_used)]

use super::*;
use crate::new_apple_text::plausible_new_price;
use eno_base::eno_run_partners::ENO_RUN_PARTNERS;
use eno_base::new_home_lines::{HEADPHONE_LINES, TV_LINES};
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_listings::new_apple::{NEW_APPLE_PREFIX, NEW_APPLE_SELLER_IDS, line_of_model};
use eno_trust::licence_stamp::licence_cleared_sql;

const FUNCTIONS: &str = include_str!("../../../../scripts/rust-login-timers-2.sql");

/// `url`: a throwaway database with the site's tables, as its owner.
pub(crate) async fn load_functions(url: &str) {
    let mut admin = PgConnection::connect(url).await.unwrap();
    sqlx::raw_sql(AssertSqlSafe(FUNCTIONS))
        .execute(&mut admin)
        .await
        .unwrap();
}

/// The time on the database's clock, which writes `updatedAt` here.
pub(crate) async fn clock(db: &Db) -> DbTime {
    sqlx::query_scalar("SELECT date_trunc('milliseconds', now() AT TIME ZONE 'utc')")
        .fetch_one(db)
        .await
        .unwrap()
}

/// The functions of the database have the rules of these constants as text.
#[test]
fn the_functions_have_the_same_rules() {
    let (_, shops) = FUNCTIONS
        .split_once("FUNCTION public.new_goods_shops()")
        .unwrap();
    let (shops, _) = shops.split_once("$$;").unwrap();
    for id in NEW_APPLE_SELLER_IDS {
        let shop = ENO_RUN_PARTNERS.iter().find(|shop| shop.seller_id == id);
        let pair = format!("('{id}', '{}'::uuid)", shop.unwrap().owner_profile_id);
        assert!(shops.contains(&pair), "{pair}");
    }
    assert_eq!(shops.matches("::uuid)").count(), NEW_APPLE_SELLER_IDS.len());
    let ids = NEW_APPLE_SELLER_IDS.map(|id| format!("'{id}'")).join(", ");
    assert!(FUNCTIONS.contains(&format!(
        r#"l."sellerId" IN ({ids}) AND l."externalId" LIKE '{NEW_APPLE_PREFIX}%'"#
    )));
    let licence = licence_cleared_sql("l.").unwrap();
    assert!(FUNCTIONS.contains(&format!("     AND {licence};")));
    let prefix = format!(r#"l."externalId" LIKE '{NEW_APPLE_PREFIX}%'"#);
    // `new_goods_shops` reads no listing, and `new_goods_expired` asks `new_goods_unconfirmed`.
    for text in FUNCTIONS
        .split("CREATE OR REPLACE FUNCTION public.")
        .skip(1)
    {
        let other = ["new_goods_shops", "new_goods_expired"];
        let other = other.iter().any(|name| text.starts_with(name));
        assert!(other || text.contains(&prefix), "{text}");
    }
}

/// What the service takes for a price of these lines is one for the database too.
#[test]
fn the_band_of_the_database_leaves_no_line_out() {
    let (low, high) = (400_000.0, 250_000_000.0);
    assert!(FUNCTIONS.contains(&format!("v.price BETWEEN {low} AND {high} ")));
    assert!(FUNCTIONS.contains("v.price BETWEEN l.price * 0.6 AND l.price * 1.4"));
    let home = TV_LINES.iter().map(|tv| tv.model);
    let home = home.chain(HEADPHONE_LINES.iter().map(|phones| phones.model));
    let other = [
        "iPhone 18 Pro",
        "iPhone 18 Pro Max",
        "iPhone Duo",
        "Galaxy A17",
        "Galaxy Z Fold8 Ultra",
        "MacBook Neo",
    ];
    for model in home.chain(other) {
        let line = line_of_model(Some(model)).unwrap();
        for price in [1.0, 100_000.0, 300_000.0, low - 1.0, high + 1.0, 1e9] {
            assert!(!plausible_new_price(&line, price), "{model} {price}");
        }
    }
}
