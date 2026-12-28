//! What the TypeScript `chatgptFeedItem` answered, serialized row and all (`w/area-feeds-1/oracle/x.ts`).

use eno_listings::serialize::FeedRow;
use serde_json::{Map, Value};

use super::*;

/// The fixture, or the full recording when `FEEDS_FULL` names the directory it was unpacked into.
fn cases() -> String {
    match std::env::var("FEEDS_FULL") {
        Ok(dir) => std::fs::read_to_string(format!("{dir}/chatgpt.jsonl")).unwrap(),
        Err(_) => include_str!("../tests/fixtures/area-feeds-1-chatgpt.jsonl").to_owned(),
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

fn maybe(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

#[test]
fn the_items_of_typescript() {
    let cases = cases();
    let mut lines = cases.lines();
    let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let mut count = 0;
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        let mut o: Map<String, Value> = head["base"].as_object().unwrap().clone();
        o.extend(case["o"].as_object().unwrap().clone());
        let r = Value::Object(o);
        let row = ChatgptRow {
            listing: FeedRow {
                id: text(&r["id"]),
                title: text(&r["title"]),
                title_vi: maybe(&r["titleVi"]),
                description: text(&r["description"]),
                description_vi: maybe(&r["descriptionVi"]),
                price: r["price"].as_f64().unwrap(),
                currency: text(&r["currency"]),
                condition: maybe(&r["condition"]),
                images: r["images"].as_array().unwrap().clone(),
                brand_slug: maybe(&r["brandSlug"]),
                model: maybe(&r["model"]),
                status: text(&r["status"]),
                subcategory_slug: maybe(&r["subcategorySlug"]),
                attributes: maybe(&r["attributes"]),
                facet_tokens: maybe(&r["facetTokens"]),
                category_slug: text(&r["categorySlug"]),
                category_name: text(&r["categoryName"]),
            },
            seller_id: text(&r["sellerId"]),
            seller_name: text(&r["sellerName"]),
        };
        let brand = maybe(&r["brandName"]);
        let ctx = ChatgptCtx {
            host: "https://eno.vn",
            brand_name: brand.as_deref(),
            exclude_mock: r["excludeMock"].as_bool().unwrap(),
        };
        match chatgpt_feed_item(&row, &ctx) {
            Ok(item) => {
                let got = js_compat::json::stringify(&item).unwrap();
                assert_eq!(Some(got.as_str()), case["e"]["line"].as_str(), "{line}");
            }
            Err(reason) => assert_eq!(Some(reason), case["e"]["withheld"].as_str(), "{line}"),
        }
        count += 1;
    }
    println!("chatgpt cases: {count}");
    assert!(count > 80, "{count}");
}

#[test]
fn only_a_plain_new_is_new() {
    for (word, want) in [
        (Some(" NEW "), "new"),
        (Some("Mới"), "new"),
        (Some("Brand  New"), "new"),
        (Some("Như mới"), "used"),
        (Some("mới 99%"), "used"),
        (Some("Đã TÂN trang"), "refurbished"),
        (None, "used"),
    ] {
        assert_eq!(condition_of(word), want, "{word:?}");
    }
    assert_eq!(absolute("h", "HTTPS://x"), "HTTPS://x");
    assert_eq!(absolute("h", "//x"), "h//x");
    assert_eq!(absolute("h", "relative.jpg"), "");
    assert_eq!(absolute("h", "htt"), "");
    assert_eq!(clean("\u{a0} a \n\u{2028} b\u{feff}"), "a b");
}
