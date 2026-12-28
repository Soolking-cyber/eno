//! `oracle/db.ts` of the unit ran `getTeacherPageRow`, `appTeacherProfile` and `appTeacherListing` on the rows of the seed files.

#![allow(clippy::unwrap_used)]

use eno_db::sqlx::{self, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use serde_json::Value;

use super::*;
use crate::page_row::get_teacher_page_row;

const SEED: [&str; 3] = [
    include_str!("../tests/fixtures/area-listings-4-seed-1.sql"),
    include_str!("../tests/fixtures/area-listings-4-seed-2.sql"),
    include_str!("../tests/fixtures/area-listings-4-seed-3.sql"),
];
const CASES: [&str; 3] = [
    include_str!("../tests/fixtures/area-listings-4-page-1.jsonl"),
    include_str!("../tests/fixtures/area-listings-4-page-2.jsonl"),
    include_str!("../tests/fixtures/area-listings-4-page-3.jsonl"),
];

fn serialized(images: &[String]) -> SerializedListing {
    let text = |s: &str| s.to_owned();
    SerializedListing {
        id: text("x"),
        title: text("T"),
        title_vi: Some(text("secret")),
        description_vi: Some(text("secret")),
        description: text("secret"),
        price: 30_000_000.0,
        price_unit: text("month"),
        is_partner_booking: false,
        is_sponsored: false,
        currency: text("VND"),
        negotiable: true,
        affiliate_url: None,
        affiliate_discount_code: None,
        affiliate_discount_percent: None,
        prev_price: Some(1.0),
        price_drop_at: None,
        drop_expires_at: None,
        urgent: false,
        urgent_until: None,
        location: text("secret"),
        district: None,
        city: text("secret"),
        lat: Some(1.0),
        lng: Some(2.0),
        condition: None,
        images: images.iter().cloned().map(Value::String).collect(),
        video: Some(text("secret")),
        category_id: text("c"),
        subcategory_slug: None,
        brand_slug: None,
        model: None,
        listing_type: text("service"),
        category: ListingCategory {
            id: text("c"),
            name: text("n"),
            name_vi: text("v"),
            slug: text("teachers"),
            icon: text("i"),
            color: text("c"),
        },
        seller_id: text("s"),
        seller: eno_base::types::ListingSeller {
            id: text("s"),
            name: text("N"),
            avatar_color: text("#fff"),
            avatar_url: None,
            rating: 5.0,
            review_count: 0,
            verified_seller: false,
            official_partner: false,
            affiliate_discount_code: None,
            affiliate_discount_percent: None,
            trust_tier: text("new"),
            trust_score: 42,
            response_rate: 0,
            response_time: text("secret"),
            member_since: text("secret"),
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
        posted_at: text("2026-01-02T03:04:05.006Z"),
        is_new: false,
        views: 0,
        saved_count: 0,
        contact_count: 0,
        availability_confirmed_at: None,
        featured: false,
        attributes: serde_json::json!({"a": "secret"}),
        year: None,
        mileage_km: None,
        engine_l: None,
        title_i18n: None,
    }
}

/// `teacherPublicVideo`, restated: the real one is another unit's, and `app_teacher_profile` calls it.
fn public_video(row: &TeacherPageRow, video: Option<&str>) -> Option<String> {
    if row.video_on_request {
        return None;
    }
    row.video_url.as_deref().or(video).map(str::to_owned)
}

/// `AREA_LISTINGS_4_DB="$(fleetdb area-listings-4)"`: it is emptied, so the two tests run one after the other (`--test-threads=1`).
async fn seeded() -> Db {
    let url = std::env::var("AREA_LISTINGS_4_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for statement in SEED
        .iter()
        .flat_map(|s| s.split(";\u{1e}\n"))
        .filter(|s| !s.trim().is_empty())
    {
        sqlx::query(sqlx::AssertSqlSafe(statement.to_owned()))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    db
}

struct Case {
    id: String,
    images: Vec<String>,
    video: Option<String>,
    /// What the card's mark answered: `shown`, `hidden` or `error`.
    identity: String,
    listing: Value,
}

fn cases() -> Vec<Case> {
    let read = |line: &str| {
        let v: Value = serde_json::from_str(line).unwrap();
        Case {
            id: v["id"].as_str().unwrap().to_owned(),
            images: serde_json::from_value(v["images"].clone()).unwrap(),
            video: v["video"].as_str().map(str::to_owned),
            identity: v["identity"].as_str().unwrap().to_owned(),
            listing: v["listing"].clone(),
        }
    };
    let all: Vec<Case> = CASES.iter().flat_map(|c| c.lines()).map(read).collect();
    assert_eq!(all.len(), 90);
    all
}

/// Text, so that the order of the keys and the form of the numbers count.
fn compare(case: &Case, teacher: AppTeacherProfile) {
    let listing = app_teacher_listing(&serialized(&case.images), teacher);
    let got = js_compat::json::stringify(&listing).unwrap();
    let want = js_compat::json::stringify(&case.listing).unwrap();
    assert_eq!(got, want, "{}", case.id);
    assert!(!got.contains("secret"), "{}", case.id);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn profiles_as_the_typescript() {
    let db = seeded().await;
    for case in cases() {
        let row = get_teacher_page_row(&db, &case.id).await.unwrap().unwrap();
        let video = public_video(&row, case.video.as_deref());
        let shown = case.identity == "shown";
        compare(&case, profile_of(&row, &case.images, video, shown));
    }
    for id in ["own-active", "nope"] {
        assert!(get_teacher_page_row(&db, id).await.unwrap().is_none());
    }
}

/// The whole call: the mark that shows, does not show or cannot be read, and the video of the page. It passed on 2026-12-27 with the
/// three lines of `teacherPublicVideo` in that unit's file.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_public_call_as_the_typescript() {
    let db = seeded().await;
    let mut errors = 0;
    for case in cases() {
        let row = get_teacher_page_row(&db, &case.id).await.unwrap().unwrap();
        let mark = match case.identity.as_str() {
            "shown" => Ok(true),
            "hidden" => Ok(false),
            _ => Err("down"),
        };
        errors += usize::from(mark.is_err());
        let video = case.video.as_deref();
        let teacher = app_teacher_profile(&row, &case.images, video, async { mark }).await;
        compare(&case, teacher);
    }
    assert!(errors > 10, "{errors}");
}
