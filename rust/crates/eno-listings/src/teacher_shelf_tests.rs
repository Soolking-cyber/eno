//! The shelf's rows and cards are compared with TypeScript's in `c_category_category_data_tests` (it has the seeded database); here the
//! names, against the recorded answer.
#![allow(clippy::unwrap_used)]

use eno_base::types::{CardSeller, ListingCategory};

use super::*;

#[test]
fn a_name_is_pinned_in_every_language_but_vietnamese_as_type_script_does() {
    let shelf = include_str!("../tests/fixtures/gap-lib-1-db-open.jsonl")
        .lines()
        .find(|l| l.starts_with(r#"["shelf","#))
        .unwrap();
    let shelf: Value = serde_json::from_str(shelf).unwrap();
    let cards = shelf[1].as_array().unwrap();
    assert_eq!(cards.len(), 6);
    for card in cards {
        let got = name_in_every_language(card["title"].as_str().unwrap());
        assert_eq!(got.len(), 22);
        assert_eq!(
            serde_json::to_string(&got).unwrap(),
            serde_json::to_string(&card["titleI18n"]).unwrap()
        );
    }
}

fn card(id: &str, images: Vec<Value>) -> SerializedListingCard {
    SerializedListingCard {
        id: id.to_owned(),
        seller_id: "s".to_owned(),
        title: format!("name {id}"),
        title_vi: Some("a stored translation".to_owned()),
        price: 1.0,
        price_unit: "VND".to_owned(),
        is_partner_booking: false,
        is_sponsored: false,
        listing_type: "sell".to_owned(),
        job_type: None,
        job_employer: None,
        job_pay: None,
        identity_mark: None,
        teacher_proof: Some(vec!["kept".to_owned()]),
        teacher_subjects: None,
        photo_focus_y: None,
        home_facts: None,
        currency: "₫".to_owned(),
        negotiable: false,
        prev_price: None,
        urgent: false,
        urgent_until: None,
        location: String::new(),
        district: None,
        city: String::new(),
        lat: None,
        lng: None,
        building_key: None,
        subcategory_slug: None,
        images,
        video: None,
        brand_slug: None,
        model: None,
        condition: None,
        good_price: false,
        verified: true,
        posted_at: String::new(),
        is_new: false,
        saved_count: 0,
        contact_count: 0,
        category: ListingCategory {
            id: "t".to_owned(),
            name: "n".to_owned(),
            name_vi: "n".to_owned(),
            slug: "teachers".to_owned(),
            icon: "i".to_owned(),
            color: "c".to_owned(),
        },
        seller: CardSeller {
            trust_score: 50,
            is_business: false,
            official_partner: false,
            unrated: false,
        },
        match_class: None,
        title_i18n: None,
        ad_id: None,
    }
}

#[test]
fn the_shelf_is_the_first_six_cards_with_a_photo() {
    let photo = || vec![Value::from("https://img.example.test/a.jpg")];
    let mut cards = vec![
        card("none", Vec::new()),
        card("empty", vec![Value::from("")]),
        card("number", vec![Value::from(1)]),
        card("null", vec![Value::Null]),
    ];
    cards.extend((1..=8).map(|n| card(&n.to_string(), photo())));
    let shelf = shelf_cards(cards);
    let ids: Vec<_> = shelf.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["1", "2", "3", "4", "5", "6"]);
    for c in &shelf {
        assert_eq!(c.title_vi.as_deref(), Some(c.title.as_str()));
        assert_eq!(c.title_i18n, Some(name_in_every_language(&c.title)));
        assert_eq!(c.teacher_proof, Some(vec!["kept".to_owned()]));
    }
}
