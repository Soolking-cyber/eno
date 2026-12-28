//! Against `oracle/feed.ts`: the TypeScript `schemaFeedItem` on made rows, and `schemaFeedBody` on a throwaway database.

#![allow(clippy::unwrap_used)] // a test that cannot read its recording fails

use std::collections::HashMap;

use serde_json::{Map, json};

use super::*;

const ROWS: &str = include_str!("../tests/fixtures/shared-lib-48-rows.jsonl");
const TODAY: &str = "2026-12-09";

fn lines(text: &str) -> impl Iterator<Item = Value> {
    text.lines().map(|line| serde_json::from_str(line).unwrap())
}

fn row(v: &Value) -> SchemaFeedRow {
    let text = |k: &str| v[k].as_str().unwrap().to_owned();
    let maybe = |k: &str| v[k].as_str().map(str::to_owned);
    let whole = |k: &str| v[k].as_i64().map(|n| i32::try_from(n).unwrap());
    let time = |k: &str| DbTime::from_millis(v[k].as_i64().unwrap()).unwrap();
    SchemaFeedRow {
        id: text("id"),
        title: text("title"),
        description: text("description"),
        images: text("images"),
        price: v["price"].as_f64().unwrap(),
        currency: text("currency"),
        price_unit: text("price_unit"),
        listing_type: text("listing_type"),
        subcategory_slug: maybe("subcategory_slug"),
        condition: maybe("condition"),
        status: text("status"),
        seller_id: text("seller_id"),
        brand_slug: maybe("brand_slug"),
        model: maybe("model"),
        attributes: maybe("attributes"),
        area_m2: v["area_m2"].as_f64(),
        year: whole("year"),
        mileage_km: whole("mileage_km"),
        district: maybe("district"),
        city: text("city"),
        posted_at: time("posted_at"),
        created_at: time("created_at"),
        category_slug: text("category_slug"),
        category_name: text("category_name"),
        seller_name: text("seller_name"),
        seller_has_owner: v["seller_has_owner"] == true,
        official_partner: v["official_partner"] == true,
        owner_account_type: maybe("owner_account_type"),
    }
}

/// The input under the TypeScript names; what is `undefined` there is left out.
fn named(l: &ListingLdInput) -> Value {
    let mut out = json!({
        "id": l.id, "url": l.url, "title": l.title, "description": l.description, "images": l.images,
        "price": l.price, "currency": l.currency, "priceUnit": l.price_unit, "listingType": l.listing_type,
        "categorySlug": l.category_slug, "categoryName": l.category_name, "subcategorySlug": l.subcategory_slug,
        "condition": l.condition, "status": l.status, "sellerId": l.seller_id, "sellerName": l.seller_name,
        "sellerHasOwner": l.seller_has_owner, "sellerIsBusiness": l.seller_is_business,
        "sellerOfficialPartner": l.seller_official_partner, "imported": l.imported, "isBooking": l.is_booking,
        "brandName": l.brand_name, "areaM2": l.area_m2, "year": l.year, "mileageKm": l.mileage_km,
        "attributes": l.attributes, "district": l.district, "city": l.city, "postedAt": l.posted_at,
        "today": l.today,
    });
    let map: &mut Map<String, Value> = out.as_object_mut().unwrap();
    for (name, value) in [("gtin", &l.gtin), ("mpn", &l.mpn)] {
        if let Some(value) = value {
            map.insert(name.to_owned(), json!(value));
        }
    }
    out
}

/// The input as TypeScript recorded it, against ours for the same row. Numbers compare by value.
fn assert_input(row: &SchemaFeedRow, brand: Option<&str>, today: &str, expected: &Value) {
    let word = |k: &str| expected[k].as_str().map(str::to_owned);
    let ids = Identifiers {
        gtin: word("gtin"),
        mpn: word("mpn"),
        identifier_exists: false,
    };
    let attributes = safe_parse(row.attributes.as_deref());
    let got = named(&ld_input(
        row,
        attributes,
        ids,
        brand,
        "https://eno.vn",
        today,
    ));
    let mut want = expected.clone();
    // An array, a number or a text as `attributes` has none of the names that are read.
    if !want["attributes"].is_object() {
        want["attributes"] = Value::Null;
    }
    assert_eq!(
        json::stringify(&json::as_javascript(got)).unwrap(),
        json::stringify(&json::as_javascript(sorted_like(want, row))).unwrap(),
    );
}

/// Our key order, so that the two compare as text.
fn sorted_like(want: Value, row: &SchemaFeedRow) -> Value {
    let none = Identifiers {
        gtin: None,
        mpn: None,
        identifier_exists: false,
    };
    let shape = named(&ld_input(row, None, none, None, "", ""));
    let mut want = want.as_object().unwrap().clone();
    let mut out = Map::new();
    for key in shape.as_object().unwrap().keys() {
        out.insert(key.clone(), want.shift_remove(key).unwrap_or(Value::Null));
    }
    out.extend(want);
    Value::Object(out)
}

#[test]
fn the_input_of_the_page_as_typescript() {
    let mut n = 0;
    for case in lines(ROWS) {
        assert_input(
            &row(&case["row"]),
            case["brand"].as_str(),
            TODAY,
            &case["input"],
        );
        n += 1;
    }
    assert!(n > 25, "{n}");
}

#[test]
fn lines_as_typescript() {
    for case in lines(ROWS) {
        let item = schema_feed_item(
            &row(&case["row"]),
            case["brand"].as_str(),
            "https://eno.vn",
            TODAY,
        );
        let line = item.map(|item| json::stringify(&item).unwrap());
        assert_eq!(line.as_deref(), case["line"].as_str(), "{}", case["row"]);
    }
}

#[test]
fn one_line_for_each_item() {
    let items = [
        Some(json!({"a": 1500000.0, "u": "/\u{2028}"})),
        None,
        Some(json!({"b": null})),
    ];
    assert_eq!(
        json_lines(items.into_iter()),
        "{\"a\":1500000,\"u\":\"/\u{2028}\"}\n{\"b\":null}\n"
    );
    assert_eq!(json_lines(std::iter::empty()), "");
}

#[test]
fn an_empty_brand_name_is_none() {
    let mut row = row(&lines(ROWS).next().unwrap()["row"]);
    let brands = HashMap::from([
        ("a".to_owned(), "A".to_owned()),
        ("b".to_owned(), String::new()),
    ]);
    for (slug, name) in [
        (Some("a"), Some("A")),
        (Some("b"), None),
        (Some("c"), None),
        (None, None),
    ] {
        row.brand_slug = slug.map(str::to_owned);
        assert_eq!(brand_of(&row, &brands), name);
    }
}

#[test]
fn the_map_as_typescript() {
    for case in lines(include_str!("../tests/fixtures/shared-lib-48-xml.jsonl")) {
        assert_eq!(
            schemamap_xml(case["origin"].as_str().unwrap()),
            case["xml"].as_str().unwrap()
        );
    }
}

#[test]
fn teachers_are_left_out_by_bound_values() {
    let mut sql = QueryBuilder::<Postgres>::new("x");
    push_without_teachers(&mut sql, Some("c"), &["s".to_owned()]);
    push_without_teachers(&mut sql, None, &[]);
    assert_eq!(
        sql.sql().as_str(),
        r#"x AND l."categoryId" <> $1 AND l."sellerId" <> ALL($2) AND l."sellerId" <> ALL($3)"#
    );
}

/// `SCHEMA_FEED_DB="$(fleetdb shared-lib-48)"`: a throwaway database, which is emptied. The submitted filter is another
/// unit's; here and in the recording it is `verified` and `active`. The reads run with the rights of `oracle/grants.toml` and no more;
/// `role.mjs --apply` made the login.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn rows_and_teacher_shops_as_typescript() {
    let url = std::env::var("SCHEMA_FEED_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let pool = sqlx::PgPool::connect(&url).await.unwrap();
    let seed = include_str!("../tests/fixtures/shared-lib-48-seed.sql");
    for statement in seed
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement.to_owned()))
            .execute(&pool)
            .await
            .unwrap();
    }
    let login = url.replacen("//postgres@", "//eno_rust_lib_48@", 1);
    let db = Db::open(&eno_db::DbConfig::new(&login).unwrap()).unwrap();

    let recorded: Vec<Value> =
        lines(include_str!("../tests/fixtures/shared-lib-48-db.jsonl")).collect();
    let mut shops = teacher_shops(&db).await.unwrap();
    shops.sort();
    assert_eq!(json!(shops), recorded[0]["shops"]);
    let category = teachers_category(&db).await.unwrap();
    assert_eq!(category.as_deref(), Some("c-te"));

    let (rows, brands) = newest(&db, |sql| {
        sql.push("l.verified AND l.status = 'active'");
        push_without_teachers(sql, category.as_deref(), &shops);
    })
    .await
    .unwrap();
    assert_eq!(json!(brands), recorded[0]["brands"]);
    assert_eq!(rows.len(), recorded.len() - 1);
    for (row, case) in rows.iter().zip(&recorded[1..]) {
        assert_eq!(brand_of(row, &brands), case["brand"].as_str());
        assert_input(row, brand_of(row, &brands), "D", &case["input"]);
    }
}
