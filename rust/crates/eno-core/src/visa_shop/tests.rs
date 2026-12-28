//! Expected values are recorded from the TypeScript: `oracle/visa.ts` runs it with Prisma on the rows of each scenario,
//! and the same statements seed the database here.

use std::sync::Arc;

use eno_bridge::Bridge;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::json;
use sqlx::Connection;

use super::*;

const SCENARIOS: [&str; 3] = [
    include_str!("../../tests/fixtures/visa_shop_0.jsonl"),
    include_str!("../../tests/fixtures/visa_shop_1.jsonl"),
    include_str!("../../tests/fixtures/visa_shop_2.jsonl"),
];
const PREFILL: &str = include_str!("../../tests/fixtures/visa_prefill.jsonl");

fn config(owner: &Value) -> Config {
    Config::new(
        owner
            .as_str()
            .map(|v| ("VISA_SHOP_OWNER_EMAIL".to_owned(), v.to_owned())),
    )
}

fn scenarios() -> impl Iterator<Item = Value> {
    SCENARIOS
        .iter()
        .flat_map(|file| file.lines())
        .map(|line| js_json::parse(line).unwrap())
}

#[test]
fn the_owners_as_recorded() {
    for case in scenarios() {
        let ours = visa_shop_owner_emails(&config(&case["env"]));
        assert_eq!(json!(ours), case["owners"], "{}", case["name"]);
    }
}

#[test]
fn the_prefill_as_recorded() {
    let mut cases = 0;
    for line in PREFILL.lines() {
        let case = js_json::parse(line).unwrap();
        let entry = case["entryType"].as_str().and_then(parse_visa_entry_type);
        let ours = visa_prefill_for_product(entry, case["start"].as_str());
        let ours = js_json::stringify(&ours).unwrap();
        assert_eq!(ours, case["out"].as_str().unwrap(), "{case}");
        cases += 1;
    }
    assert!(cases > 40);
}

#[tokio::test]
async fn a_database_that_is_down_reads_as_no_shop() {
    let db = Db::open(&DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap()).unwrap();
    let cfg = Config::default();
    assert_eq!(visa_shop_seller(&db, &cfg).await, None);
    assert!(visa_shop_listings(&db, &cfg).await.is_empty());
    assert!(visa_shop_products(&db, &cfg).await.is_empty());
    assert_eq!(resolve_visa_product(&db, &cfg, "x").await, None);
}

fn price(value: f64) -> Value {
    if value.is_finite() {
        json!(value)
    } else {
        json!(number::to_string(value))
    }
}

fn shown(l: &VisaShopListing) -> Value {
    json!({
        "id": l.id, "title": l.title, "titleVi": l.title_vi, "description": l.description,
        "price": price(l.price), "currency": l.currency, "priceUnit": l.price_unit, "images": l.images,
        "verified": l.verified, "status": l.status, "externalId": l.external_id,
        "entryType": l.entry_type, "speed": l.speed,
    })
}

/// Numbers compare by value: `1` and `1.0` are one number in the recording.
fn same(a: &Value) -> String {
    js_json::stringify(a).unwrap()
}

/// Listed (decision 21): TypeScript reads such a number as infinity; here the whole text is unreadable.
#[test]
fn a_number_beyond_a_double_leaves_the_attributes_unset() {
    assert_eq!(
        attributes_of(Some(r#"{"visaSpeed":"1H","n":1e400}"#)),
        (None, None)
    );
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_shop_as_recorded() {
    let url = std::env::var("ENO_TEST_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "only the throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    // The rows are seeded outside the pool, whose doors are for single statements of the app.
    let mut seed = sqlx::PgConnection::connect(&url).await.unwrap();
    let mut seen = 0;
    for case in scenarios() {
        let name = case["name"].as_str().unwrap();
        for sql in case["sql"].as_array().unwrap() {
            let sql = sql.as_str().unwrap().to_owned();
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
                .execute(&mut seed)
                .await
                .unwrap();
        }
        let cfg = config(&case["env"]);
        let seller = visa_shop_seller(&db, &cfg).await;
        assert_eq!(same(&json!(seller)), same(&case["seller"]), "{name}");
        let listings = visa_shop_listings(&db, &cfg).await;
        let theirs = case["listings"].as_array().unwrap();
        let ours: Vec<Value> = listings.iter().map(shown).collect();
        let ids = |all: &[Value]| all.iter().map(|l| l["id"].clone()).collect::<Vec<_>>();
        assert_eq!(ids(&ours), ids(theirs), "{name}");
        for (ours, theirs) in ours.iter().zip(theirs) {
            assert_eq!(same(ours), same(theirs), "{name}");
        }
        let for_sale = visa_shop_products_for_sale(&db, &cfg).await;
        let for_sale: Vec<&str> = for_sale.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(json!(for_sale), case["forSale"], "{name}");
        for at in case["products"].as_array().unwrap() {
            let now = at["now"].as_f64().unwrap();
            let ours = products_at(visa_shop_products_for_sale(&db, &cfg).await, now);
            let ready: Vec<bool> = ours
                .iter()
                .map(|p| is_visa_product_ready_for_auto_fill(Some(p)))
                .collect();
            assert_eq!(json!(ready), at["ready"], "{name}");
            assert_eq!(same(&json!(ours)), same(&at["products"]), "{name}");
        }
        let anchor = find_visa_generic_anchor(&db, &cfg).await;
        assert_eq!(json!(anchor.map(|a| a.id)), case["anchor"], "{name}");
        let cx = Cx {
            db: db.clone(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: Arc::new(cfg),
        };
        for (id, is) in case["is"].as_object().unwrap() {
            assert_eq!(
                *is,
                is_visa_shop_listing(&cx, id).await.unwrap(),
                "{name} {id}"
            );
        }
        seen += 1;
    }
    assert_eq!(seen, 14);
}
