//! Expected values are recorded from `src/lib/gone-listing.ts`. The other units' parts are stood in for.

#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;
use crate::import_screen::SkipReason;
use js_compat::text::{nfd, to_lower_case};

fn fold(s: &str) -> String {
    let marked: String = nfd(&to_lower_case(s))
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| if c == 'đ' { 'd' } else { c })
        .collect();
    one_space(&marked)
}

/// The recording says what the journal, the screen and the shop rules answered: the id and the title carry it.
const STAND: Rules = Rules {
    fold,
    journaled: |id| id.starts_with('j'),
    screen: |row| {
        if row.title == Some("banned") {
            ScreenOutcome::Skip {
                reason: SkipReason::AdBanned,
                rule: String::new(),
                matched: String::new(),
            }
        } else {
            ScreenOutcome::Import
        }
    },
    partner_shown: |p, links_out| p == Some(true) && !links_out,
    linked_shop: |s, carries| {
        s["ownerId"].is_null()
            && s["officialPartner"] == false
            && (carries || s["id"] == "import-seller")
    },
    site_name: || "eno.vn",
};

#[test]
fn every_pattern_compiles() {
    assert!(NOISE.is_some() && SPEC.is_some() && SEPARATOR.is_some());
    assert!(PUNCT_EDGES.is_some() && BRACKETS.is_some() && AMP.is_some());
}

#[test]
fn the_decision_as_typescript() {
    let mut n = 0;
    for line in include_str!("../../tests/fixtures/shared-lib-19-gone.jsonl").lines() {
        let v: Value = serde_json::from_str(line).unwrap();
        let r = &v["row"];
        let text = |k: &str| r[k].as_str().map(str::to_owned);
        let row = GoneCandidate {
            id: text("id").unwrap(),
            updated_at: DbTime::from_millis(r["updatedAt"].as_i64().unwrap()).unwrap(),
            verified: r["verified"].as_bool().unwrap(),
            status: text("status").unwrap(),
            listing_type: text("listingType").unwrap(),
            compliance_status: text("complianceStatus").unwrap(),
            affiliate_url: text("affiliateUrl"),
            title: text("title").unwrap(),
            title_vi: text("titleVi"),
            description: text("description"),
            description_vi: text("descriptionVi"),
            subcategory_slug: text("subcategorySlug"),
            category: serde_json::from_value(r["category"].clone()).unwrap(),
            seller: serde_json::from_value(r["seller"].clone()).unwrap(),
        };
        assert_eq!(
            is_gone_with(&STAND, Some(&row)),
            v["out"].as_bool().unwrap(),
            "{r}"
        );
        n += 1;
    }
    assert!(n > 100, "{n}");
    assert!(!is_gone_with(&STAND, None));
}

#[test]
fn words_as_typescript() {
    let mut n = 0;
    for line in include_str!("../../tests/fixtures/shared-lib-19-keywords.jsonl").lines() {
        let v: Value = serde_json::from_str(line).unwrap();
        let (title, brand) = (v[0].as_str().unwrap(), v[1].as_str());
        assert_eq!(
            keywords_with(&STAND, title, brand),
            v[2].as_str().unwrap(),
            "{title:?} {brand:?}"
        );
        n += 1;
    }
    assert!(n > 200, "{n}");
}

#[test]
fn queries_titles_and_views_as_typescript() {
    let mut n = 0;
    for line in include_str!("../../tests/fixtures/shared-lib-19-query.jsonl").lines() {
        let v: Value = serde_json::from_str(line).unwrap();
        let (title, title_vi, lang) = (
            v["title"].as_str().unwrap(),
            v["titleVi"].as_str(),
            v["lang"].as_str(),
        );
        let got = query_with(
            &STAND,
            title,
            title_vi,
            v["model"].as_str(),
            v["brand"].as_str(),
            lang,
        );
        assert_eq!(got, v["query"].as_str().unwrap(), "{v}");
        let meta = meta_with(&STAND, title, title_vi, lang);
        assert_eq!(meta.title, v["meta"]["title"].as_str().unwrap(), "{v}");
        assert_eq!(
            serde_json::json!({"index": meta.index, "follow": meta.follow}),
            v["meta"]["robots"]
        );
        n += 1;
    }
    assert!(n > 100, "{n}");
    let row = serde_json::json!({"id": "a", "title": "t", "titleVi": null, "subcategorySlug": "s",
        "brandSlug": null, "model": "m", "category": {"slug": "c"}, "price": 1});
    let view = gone_listing_view(&serde_json::from_value(row).unwrap());
    assert_eq!(
        serde_json::to_value(view).unwrap(),
        serde_json::json!({"id": "a", "title": "t", "titleVi": null, "categorySlug": "c",
            "subcategorySlug": "s", "brandSlug": null, "model": "m"})
    );
}
