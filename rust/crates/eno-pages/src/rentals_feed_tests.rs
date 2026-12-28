//! What the TypeScript `rentalFeedRow` answered (`w/area-feeds-1/oracle/x.ts`).

use eno_listings::serialize::RentalFeedRow;
use serde_json::{Map, Value};

use super::*;

fn cases() -> String {
    match std::env::var("FEEDS_FULL") {
        Ok(dir) => std::fs::read_to_string(format!("{dir}/rentals.jsonl")).unwrap(),
        Err(_) => include_str!("../tests/fixtures/area-feeds-1-rentals.jsonl").to_owned(),
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

fn maybe(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

#[test]
fn the_rows_of_typescript() {
    let cases = cases();
    let mut lines = cases.lines();
    let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let storage = head["storage"].as_str().unwrap();
    let mut count = 0;
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        let mut o: Map<String, Value> = head["base"].as_object().unwrap().clone();
        o.extend(case["o"].as_object().unwrap().clone());
        let r = Value::Object(o);
        let row: RentalRow = RentalFeedRow {
            id: text(&r["id"]),
            title: text(&r["title"]),
            title_vi: maybe(&r["titleVi"]),
            description: text(&r["description"]),
            price: r["price"].as_f64().unwrap(),
            price_unit: text(&r["priceUnit"]),
            currency: text(&r["currency"]),
            images: serde_json::from_value(r["images"].clone()).unwrap(),
            seller_id: text(&r["sellerId"]),
            status: text(&r["status"]),
            subcategory_slug: maybe(&r["subcategorySlug"]),
            attributes: maybe(&r["attributes"]),
            city: text(&r["city"]),
            district: maybe(&r["district"]),
            area_m2: r["areaM2"].as_f64(),
        };
        let host = head["host"].as_str().unwrap();
        match rental_feed_row(&row, host, storage, "eno.vn") {
            Ok(cells) => assert_eq!(
                serde_json::json!(cells.as_slice()),
                case["e"]["row"],
                "{line}"
            ),
            Err(reason) => assert_eq!(Some(reason), case["e"]["excluded"].as_str(), "{line}"),
        }
        count += 1;
    }
    println!("rental cases: {count}");
    assert!(count > 80, "{count}");
}

#[test]
fn the_cuts_keep_whole_characters() {
    assert_eq!(cut("abc", 3), "abc");
    assert_eq!(cut("ab🏠", 3), "ab");
    assert_eq!(cut("a🏠b", 3), "a🏠");
    // Half of 8 is 4: a space at 4 is not past it.
    assert_eq!(clip("abcd efgh ij", 8), "abcd ef…");
    assert_eq!(clip("abcde fgh ij", 8), "abcde…");
    assert_eq!(clip("abc, · d efgh", 9), "abc…");
    assert_eq!(clip("abcdef, ·  ghij", 11), "abcdef…");
}

#[test]
fn the_labels() {
    assert_eq!(product_type(Some(0.0)), "Rentals > Apartment > Studio");
    assert_eq!(product_type(Some(1.0)), "Rentals > Apartment > 1 bedroom");
    assert_eq!(product_type(Some(2.0)), "Rentals > Apartment > 2 bedrooms");
    assert_eq!(
        product_type(Some(12.0)),
        "Rentals > Apartment > 6+ bedrooms"
    );
    assert_eq!(product_type(None), "Rentals > Apartment");
    assert_eq!(unit_name(Some(2.0)), "2BR apartment");
    assert_eq!(price_band(9_999_999.0), "lt10m");
    assert_eq!(price_band(10_000_000.0), "10-20m");
    assert_eq!(price_band(40_000_000.0), "40m-plus");
    assert_eq!(source_label("cmub0wead0000zrq418bqq27m"), "rever");
    // TypeScript's plain object answers these with a function of its prototype; a seller's id is never such a word.
    assert_eq!(source_label("constructor"), "eno");
    assert_eq!(without_brackets("District 7 (Phu My Hung) "), "District 7");
    assert_eq!(without_brackets("A (b) c"), "A (b) c");
    assert_eq!(without_brackets("A ((b) (c)"), "A ((b)");
    assert_eq!(without_brackets("A) "), "A) ");
    assert_eq!(
        rental_link("https://eno.vn//", "x"),
        "https://eno.vn/listings/x?utm_source=facebook&utm_medium=catalog&utm_campaign=rentals"
    );
}
