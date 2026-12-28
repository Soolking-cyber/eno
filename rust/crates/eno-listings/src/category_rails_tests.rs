//! The reads are tested with the recordings in `business_rail_tests.rs`.

use eno_base::types::{CardSeller, ListingCategory};

use super::*;

fn card(id: &str, seller: &str) -> SerializedListingCard {
    let text = String::new;
    SerializedListingCard {
        id: id.to_owned(),
        seller_id: seller.to_owned(),
        title: text(),
        title_vi: None,
        price: 1.0,
        price_unit: text(),
        is_partner_booking: false,
        is_sponsored: false,
        listing_type: "sell".to_owned(),
        job_type: None,
        job_employer: None,
        job_pay: None,
        identity_mark: None,
        teacher_proof: None,
        teacher_subjects: None,
        photo_focus_y: None,
        home_facts: None,
        currency: text(),
        negotiable: false,
        prev_price: None,
        urgent: false,
        urgent_until: None,
        location: text(),
        district: None,
        city: text(),
        lat: None,
        lng: None,
        building_key: None,
        subcategory_slug: None,
        images: Vec::new(),
        video: None,
        brand_slug: None,
        model: None,
        condition: None,
        good_price: false,
        verified: true,
        posted_at: text(),
        is_new: false,
        saved_count: 0,
        contact_count: 0,
        category: ListingCategory {
            id: text(),
            name: text(),
            name_vi: text(),
            slug: "electronics".to_owned(),
            icon: text(),
            color: text(),
        },
        seller: CardSeller {
            trust_score: 100,
            is_business: false,
            official_partner: false,
            unrated: false,
        },
        match_class: None,
        title_i18n: None,
        ad_id: None,
    }
}

/// `category-rails.test.ts`: what is shown above leaves a shelf only while four cards stay.
#[test]
fn a_shelf_is_never_emptied_by_what_stands_above_it() {
    let shelf = |cards: usize, above: &[&str], take| {
        let names: Vec<String> = (0..cards).map(|at| format!("l{at}")).collect();
        let pool = Pool {
            slug: "electronics".to_owned(),
            cards: names.iter().map(|id| card(id, id)).collect(),
            crowded: false,
        };
        let above = above.iter().map(|id| (*id).to_owned()).collect();
        let ids: Vec<String> = pool.shelf(&above, take).into_iter().map(|c| c.id).collect();
        ids.join(" ")
    };
    assert_eq!(shelf(12, &["l0", "l1"], 8), "l2 l3 l4 l5 l6 l7 l8 l9");
    assert_eq!(shelf(5, &["l0"], 8), "l1 l2 l3 l4");
    assert_eq!(shelf(4, &["l0"], 8), "l0 l1 l2 l3");
    assert_eq!(shelf(4, &[], 2), "l0 l1");
}
