//! `listing_jsonld.rs` against what the TypeScript answered (`w/shared-lib-27/oracle/ld.ts`).
#![allow(clippy::unwrap_used)]

use super::*;

/// A number, or one JSON cannot write.
fn double(v: &Value) -> Option<f64> {
    match v.get("odd").and_then(Value::as_str) {
        Some("NaN") => Some(f64::NAN),
        Some("Infinity") => Some(f64::INFINITY),
        Some("-0") => Some(-0.0),
        Some(other) => other.parse().ok(),
        None => v.as_f64(),
    }
}

fn input(base: &Value, given: &Value) -> ListingLdInput {
    let of = |name: &str| given.get(name).unwrap_or(&base[name]);
    let word = |name: &str| of(name).as_str().map(str::to_owned);
    let must = |name: &str| word(name).unwrap();
    let yes = |name: &str| of(name).as_bool().unwrap();
    let whole = |name: &str| of(name).as_i64().map(|n| i32::try_from(n).unwrap());
    ListingLdInput {
        id: must("id"),
        url: must("url"),
        title: must("title"),
        description: must("description"),
        images: serde_json::from_value(of("images").clone()).unwrap(),
        price: double(of("price")).unwrap(),
        currency: must("currency"),
        price_unit: word("priceUnit"),
        listing_type: must("listingType"),
        category_slug: must("categorySlug"),
        category_name: must("categoryName"),
        subcategory_slug: word("subcategorySlug"),
        condition: word("condition"),
        status: must("status"),
        seller_id: must("sellerId"),
        seller_name: must("sellerName"),
        seller_has_owner: yes("sellerHasOwner"),
        seller_is_business: yes("sellerIsBusiness"),
        seller_official_partner: yes("sellerOfficialPartner"),
        imported: yes("imported"),
        is_booking: yes("isBooking"),
        brand_name: word("brandName"),
        gtin: word("gtin"),
        mpn: word("mpn"),
        area_m2: double(of("areaM2")),
        year: whole("year"),
        mileage_km: whole("mileageKm"),
        attributes: of("attributes").as_object().cloned(),
        district: word("district"),
        city: word("city"),
        posted_at: must("postedAt"),
        today: must("today"),
    }
}

#[test]
fn as_the_typescript() {
    holds(include_str!("../tests/fixtures/shared-lib-27-ld-1.jsonl"));
    holds(include_str!("../tests/fixtures/shared-lib-27-ld-2.jsonl"));
}

#[test]
#[ignore = "needs the full recording: SL27_LD"]
fn as_the_typescript_in_full() {
    holds(&std::fs::read_to_string(std::env::var("SL27_LD").unwrap()).unwrap());
}

fn holds(recorded: &str) {
    let mut lines = recorded.lines();
    let base: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let (mut n, mut items) = (0, 0);
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        let l = input(&base, &case[0]);
        let kind = listing_ld_kind(&l.listing_type, &l.category_slug).map(|kind| match kind {
            LdKind::Rental => "rental",
            LdKind::Goods => "goods",
            LdKind::Service => "service",
            LdKind::Job => "job",
        });
        assert_eq!(kind, case[1].as_str(), "{line}");
        let publishes = publishes_job_posting(
            l.imported,
            &l.status,
            l.seller_has_owner,
            l.seller_is_business,
            l.seller_official_partner,
        );
        assert_eq!(Some(publishes), case[2].as_bool(), "{line}");
        let item = listing_json_ld(&l).map(|item| js_compat::json::stringify(&item).unwrap());
        assert_eq!(item.as_deref(), case[3].as_str(), "{line}");
        n += 1;
        items += usize::from(item.is_some());
    }
    assert!(n > 100 && items > 50, "{n} {items}");
}
