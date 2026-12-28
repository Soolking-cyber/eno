#![allow(clippy::unwrap_used)]

use eno_base::types::{ListingCategory, ListingSeller};
use indexmap::IndexMap;
use js_compat::json::stringify;
use serde_json::json;

use super::*;

fn listing() -> SerializedListing {
    let text = str::to_owned;
    SerializedListing {
        id: text("l1"),
        title: text("T"),
        title_vi: None,
        description_vi: Some(text("mô tả")),
        description: text("A \"long\" one"),
        price: 12_000_000.0,
        price_unit: text("VND"),
        is_partner_booking: false,
        is_sponsored: false,
        currency: text("₫"),
        negotiable: true,
        affiliate_url: None,
        affiliate_discount_code: None,
        affiliate_discount_percent: Some(5),
        prev_price: Some(12_500_000.5),
        price_drop_at: None,
        drop_expires_at: None,
        urgent: false,
        urgent_until: None,
        location: text("x"),
        district: None,
        city: text("y"),
        lat: Some(10.5),
        lng: None,
        condition: Some(text("used")),
        images: vec![json!("a"), json!(1)],
        video: None,
        category_id: text("c"),
        subcategory_slug: None,
        brand_slug: None,
        model: None,
        listing_type: text("sell"),
        category: ListingCategory {
            id: text("c"),
            name: text("n"),
            name_vi: text("v"),
            slug: text("s"),
            icon: text("i"),
            color: text("sky"),
        },
        seller_id: text("s"),
        seller: ListingSeller {
            id: text("s"),
            name: text("n"),
            avatar_color: text("c"),
            avatar_url: None,
            rating: 4.0,
            review_count: 1,
            verified_seller: false,
            official_partner: false,
            affiliate_discount_code: None,
            affiliate_discount_percent: None,
            trust_tier: text("t"),
            trust_score: 1,
            response_rate: 2,
            response_time: text("r"),
            member_since: text("2026"),
            phone: None,
            is_business: false,
            unrated: true,
        },
        verified: true,
        status: text("active"),
        verification_method: None,
        verified_at: None,
        verified_by: None,
        verification_notes: None,
        posted_at: text("p"),
        is_new: false,
        views: 3,
        saved_count: 4,
        contact_count: 5,
        availability_confirmed_at: None,
        featured: false,
        attributes: json!({ "description": "stays", "b": 1, "a": 2 }),
        year: None,
        mileage_km: None,
        engine_l: Some(1.5),
        title_i18n: Some(IndexMap::from([
            (text("ko"), text("k")),
            (text("de"), text("d")),
        ])),
    }
}

/// `oracle/related.ts`: the listing before and after `railListing`, as text, so the order of the keys counts too.
#[test]
fn the_two_descriptions_go_and_nothing_else() {
    let lines = include_str!("../tests/fixtures/shared-lib_core-5-rail-listing.jsonl");
    let listings = [
        listing(),
        SerializedListing {
            description_vi: None,
            ..listing()
        },
        SerializedListing {
            title_i18n: None,
            ..listing()
        },
    ];
    let expected: Vec<&str> = lines.lines().collect();
    let got: Vec<String> = listings
        .into_iter()
        .map(|l| {
            let before = stringify(&l).unwrap();
            format!("[{before},{}]", stringify(&rail_listing(l)).unwrap())
        })
        .collect();
    assert_eq!(got, expected);
}
