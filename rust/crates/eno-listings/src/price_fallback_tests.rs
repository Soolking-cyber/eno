//! `shared-lib-40-fallback*.jsonl` is what `oracle/pure.ts` recorded from TypeScript.

#![allow(clippy::unwrap_used, clippy::panic)]

use eno_db::{Db, DbConfig, RoleCheck};
use serde_json::json;
use sqlx::{Connection, PgConnection};

use super::*;

fn text(v: &Value) -> Option<&str> {
    v.as_str()
}

fn attrs(v: &Value) -> Option<Attrs<'_>> {
    match v {
        Value::String(stored) => Some(Attrs::Stored(stored)),
        Value::Object(form) => Some(Attrs::Form(form)),
        _ => None,
    }
}

fn facet(f: Fallback) -> Value {
    match f {
        Fallback::None => Value::from("undefined"),
        Fallback::Shelf => Value::Null,
        Fallback::Facet(key) => Value::from(key),
    }
}

#[test]
fn keys_as_typescript() {
    let mut n = 0;
    for line in include_str!("../tests/fixtures/shared-lib-40-fallback.jsonl").lines() {
        // [category, subcategory, attributes, facet for, band key, facet key read, value read]
        let c: Vec<Value> = serde_json::from_str(line).unwrap();
        let (cat, sub) = (text(&c[0]), text(&c[1]));
        assert_eq!(facet(fallback_facet_for(cat, sub)), c[3], "{line}");
        assert_eq!(
            fallback_band_key(cat, sub, attrs(&c[2])).as_deref(),
            text(&c[4]),
            "{line}"
        );
        assert_eq!(
            read_facet_value(attrs(&c[2]), text(&c[5]).unwrap()).as_deref(),
            text(&c[6]),
            "{line}"
        );
        n += 1;
    }
    assert!(n > 300);
}

#[test]
fn table_as_typescript() {
    let want: Value = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib-40-fallback-map.jsonl"
    ))
    .unwrap();
    assert_eq!(serde_json::to_value(fallback_map_rows()).unwrap(), want);
    assert_eq!(fallback_map_rows().len(), 103);
}

/// The contract is exported from the TypeScript, and CI checks the export: when a shelf changes there, this fails until Rust follows.
#[test]
fn the_constants_are_those_of_the_contract() {
    let file: Value =
        serde_json::from_str(include_str!("../../../contract/price-rules.json")).unwrap();
    let shelves = FALLBACK_FACET.map(|(shelf, facet)| json!({ "shelf": shelf, "facet": facet }));
    assert_eq!(file["fallbackFacet"], json!(shelves.as_slice()));
    assert_eq!(file["fallbackNever"], json!(FALLBACK_NEVER_CATEGORIES));
    assert_eq!(file["fallbackMinSellers"], json!(FALLBACK_MIN_SELLERS));
}

/// NEEDS.md: the two statements of `price_stat.rs` through their public names. `SHARED_LIB_40_DB="$(fleetdb shared-lib-40)"`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_band_is_written_and_read_under_these_keys() {
    let url = std::env::var("SHARED_LIB_40_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::connect(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off))
        .await
        .unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::raw_sql(
        r#"TRUNCATE "Listing", "Seller", "Category", "Profile", "PriceStat" CASCADE;
        INSERT INTO "Category" (id, name, "nameVi", slug, icon, color) VALUES ('c1','a','a','furniture-appliances','i','c');
        INSERT INTO "Seller" (id, name) VALUES ('s1','a'), ('s2','b'), ('s3','c');
        INSERT INTO "Listing" (id, title, description, price, location, city, images, "categoryId", "sellerId", "updatedAt",
                               "subcategorySlug", condition, "listingType", verified, attributes)
        SELECT 'l' || n, 't', 'd', 1000000 + n * 100000, 'x', 'y', '', 'c1', 's' || (1 + n % 3), now(),
               'beds-mattresses', 'used', 'sell', true, '{"material":"wood"}' FROM generate_series(0, 5) AS n;"#,
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let scope = crate::price_stat::ListingSellerScope {
        allow: None,
        deny: Vec::new(),
    };
    let written = crate::price_stat::upsert_fallback_stats(db.one_write(), &scope)
        .await
        .unwrap();
    assert_eq!(written, 1);
    let band = crate::price_stat::get_price_band(
        &db,
        crate::price_stat::PriceBandQuery {
            brand_slug: None,
            model: None,
            category_slug: Some("furniture-appliances"),
            subcategory_slug: Some("beds-mattresses"),
            listing_type: Some("sell"),
            condition: Some("used"),
            year: None,
            attributes: Some(Attrs::Stored(r#"{"material":"wood"}"#)),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (band.n, band.p25, band.median, band.p75),
        (6, 1_125_000, 1_250_000, 1_375_000)
    );
}
