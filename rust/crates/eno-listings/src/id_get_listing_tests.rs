//! Against what `get-listing.ts` answered over the same rows (`oracle/x.ts` of the unit), under four edition settings.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use eno_base::edition::{Edition, EditionConfig};
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

#[test]
fn the_rule_is_that_of_get_listing_test_ts() {
    assert!(listing_is_viewable(Some((true, "active"))));
    assert!(listing_is_viewable(Some((true, "sold"))));
    assert!(!listing_is_viewable(None));
    for status in [
        "hidden", "held", "", "draft", "expired", "removed", "pending", "ACTIVE", "active ",
    ] {
        assert!(!listing_is_viewable(Some((true, status))), "{status}");
    }
    assert!(!listing_is_viewable(Some((false, "active"))));
    assert!(!listing_is_viewable(Some((false, "sold"))));
}

/// The row as the oracle wrote TypeScript's.
fn view(row: &FullListing) -> Value {
    let (l, ms) = (&row.listing, |t: Option<DbTime>| t.map(DbTime::millis));
    let (c, s) = (&l.category, &l.seller);
    let mut out = json!({
        "id": l.id, "title": l.title, "titleVi": l.title_vi, "description": l.description,
        "descriptionVi": l.description_vi, "price": l.price, "priceUnit": l.price_unit, "currency": l.currency,
        "negotiable": l.negotiable, "previousPrice": l.previous_price, "affiliateUrl": l.affiliate_url,
        "affiliateDiscountCode": l.affiliate_discount_code, "affiliateDiscountPercent": l.affiliate_discount_percent,
        "priceDropAt": ms(l.price_drop_at), "urgentUntil": ms(l.urgent_until), "location": l.location,
        "district": l.district, "city": l.city, "lat": l.lat, "lng": l.lng, "condition": l.condition,
        "images": l.images, "video": l.video, "categoryId": l.category_id, "subcategorySlug": l.subcategory_slug,
        "listingType": l.listing_type, "brandSlug": l.brand_slug, "model": l.model, "sellerId": l.seller_id,
    });
    let rest = json!({
        "verified": l.verified, "status": l.status, "availabilityConfirmedAt": ms(l.availability_confirmed_at),
        "postedAt": l.posted_at.millis(), "createdAt": l.created_at.millis(), "views": l.views,
        "savedCount": l.saved_count, "contactCount": l.contact_count, "featured": l.featured,
        "attributes": l.attributes, "year": l.year, "mileageKm": l.mileage_km, "engineL": l.engine_l,
        "category": {"id": c.id, "name": c.name, "nameVi": c.name_vi, "slug": c.slug, "icon": c.icon, "color": c.color},
        "seller": {
            "id": s.id, "name": s.name, "avatarColor": s.avatar_color, "avatarUrl": s.avatar_url,
            "rating": s.rating, "reviewCount": s.review_count, "verifiedSeller": s.verified_seller,
            "officialPartner": s.official_partner, "affiliateDiscountCode": s.affiliate_discount_code,
            "affiliateDiscountPercent": s.affiliate_discount_percent, "trustTier": s.trust_tier,
            "trustScore": s.trust_score, "responseRate": s.response_rate, "responseTime": s.response_time,
            "memberSince": s.member_since.millis(), "ownerId": s.owner_id,
        },
        "owner": l.owner.as_ref().map(|o| json!({"accountType": o.account_type, "avatarUrl": o.avatar_url})),
        "updatedAt": row.updated_at.millis(), "complianceStatus": row.compliance_status,
        "lastSeenAt": ms(row.owner_last_seen_at), "handle": row.handle,
    });
    let fields = rest.as_object().unwrap().clone();
    out.as_object_mut().unwrap().extend(fields);
    out
}

fn kind(error: &ListingError) -> Value {
    match error {
        ListingError::Scope(ScopeError::Desk(_)) => json!({"err": "scope"}),
        _ => json!({"err": "db"}),
    }
}

fn answer(got: Result<bool, ListingError>) -> Value {
    got.map_or_else(|e| kind(&e), Value::from)
}

/// `record.sh`: the settings, the desk list and the allow-list.
const SETTINGS: [(&str, &[&str], &[&str], &str); 4] = [
    (
        "open",
        &["desk@example.test", "gone@example.test"],
        &[],
        include_str!("../tests/fixtures/id_get_listing_open.jsonl"),
    ),
    (
        "allow",
        &["desk@example.test"],
        &[
            "shop@example.test",
            "person@example.test",
            "desk@example.test",
        ],
        include_str!("../tests/fixtures/id_get_listing_allow.jsonl"),
    ),
    (
        "nodesk",
        &["nobody@example.test"],
        &[],
        include_str!("../tests/fixtures/id_get_listing_nodesk.jsonl"),
    ),
    (
        "short",
        &["desk@example.test"],
        &["shop@example.test", "missing@example.test"],
        include_str!("../tests/fixtures/id_get_listing_short.jsonl"),
    ),
];

/// What TypeScript's `isGoneListing` said of this very row, after a look that the row handed over is the recorded one.
/// With `ID_GET_LISTING_REAL_GONE=1` the real rule answers instead: it needs `linked_seller`, `publish_guard` and
/// `ad_banned`, which other units write.
fn recorded_gone(
    row: Option<&GoneCandidate>,
    want: &Value,
    rows: &HashMap<String, String>,
) -> bool {
    if std::env::var_os("ID_GET_LISTING_REAL_GONE").is_some() {
        return is_gone_listing(row);
    }
    let Some(c) = row else { return false };
    let r: Value = serde_json::from_str(&rows[&c.id]).unwrap();
    let got = json!([
        c.updated_at.millis(),
        c.verified,
        c.status,
        c.listing_type,
        c.compliance_status,
        c.affiliate_url,
        c.title,
        c.title_vi,
        c.description,
        c.description_vi,
        c.subcategory_slug,
        c.category.slug,
        c.seller.id,
        c.seller.owner_id,
        c.seller.official_partner,
        c.seller.name,
    ]);
    let (cat, s) = (&r["category"], &r["seller"]);
    let recorded = json!([
        r["updatedAt"],
        r["verified"],
        r["status"],
        r["listingType"],
        r["complianceStatus"],
        r["affiliateUrl"],
        r["title"],
        r["titleVi"],
        r["description"],
        r["descriptionVi"],
        r["subcategorySlug"],
        cat["slug"],
        s["id"],
        s["ownerId"],
        s["officialPartner"],
        s["name"],
    ]);
    assert_eq!(got, recorded, "{}", c.id);
    want["gone"].as_bool().unwrap()
}

/// `ID_GET_LISTING_DB="$(fleetdb shared-app_lang_listings_id_pdp_-1)"`: it is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_over_the_same_rows() {
    let url = std::env::var("ID_GET_LISTING_DB").unwrap();
    let throwaway = url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_");
    assert!(throwaway, "not a throwaway database");
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for line in include_str!("../tests/fixtures/id_get_listing_seed.jsonl").lines() {
        let sql: String = serde_json::from_str(line).unwrap();
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    // `ID_GET_LISTING_LOGIN`: the same database with the login that `role.mjs --apply` makes of `oracle/grants.toml`. Then a grant
    // that is missing there fails the test, which `postgres` cannot notice.
    let login = std::env::var("ID_GET_LISTING_LOGIN").unwrap_or_else(|_| url.clone());
    assert_eq!(
        login.split_once('@').unwrap().1,
        url.split_once('@').unwrap().1
    );
    let config = DbConfig::new(&login).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();

    let recorded = [
        include_str!("../tests/fixtures/id_get_listing_rows_1.jsonl"),
        include_str!("../tests/fixtures/id_get_listing_rows_2.jsonl"),
    ];
    let rows: HashMap<String, String> = recorded
        .iter()
        .flat_map(|file| file.lines())
        .map(|line| {
            let row: Value = serde_json::from_str(line).unwrap();
            (row["id"].as_str().unwrap().to_owned(), line.to_owned())
        })
        .collect();

    let mut asked = 0;
    for (name, hidden, allowed, answers) in SETTINGS {
        let owned = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect();
        let edition = EditionConfig {
            edition: Edition::Marketplace,
            hidden_desk_emails: owned(hidden),
            allowed_emails: owned(allowed),
            visa_emails: Vec::new(),
            trip_emails: Vec::new(),
        };
        let scope = EditionScope::new(db.clone(), &edition);
        for line in answers.lines() {
            let want: Value = serde_json::from_str(line).unwrap();
            let id = want["id"].as_str().unwrap();
            let memo = ListingMemo::new(RequestMemo::new());
            let gone = |row: Option<&GoneCandidate>| recorded_gone(row, &want, &rows);
            let viewable = answer(viewable_by(&db, &scope, &memo, id, gone).await);
            assert_eq!(viewable, want["viewable"], "{name} {id:?}");
            // TypeScript counted a failed lookup of the scope as no read; its counter stood before the query.
            let full_read = cell(&memo.answers.rows, id).initialized();
            if viewable.is_boolean() {
                let reads = 1 + i64::from(full_read);
                assert_eq!(json!(reads), want["reads"], "{name} {id:?} reads");
            }
            let row = get_listing(&db, &scope, &memo, id).await;
            match row {
                Err(error) => assert_eq!(kind(&error), want["row"], "{name} {id:?}"),
                Ok(None) => assert_eq!(Value::Null, want["row"], "{name} {id:?}"),
                Ok(Some(row)) => {
                    assert_eq!(want["row"], "row", "{name} {id:?}");
                    let got = js_compat::json::stringify(&view(&row)).unwrap();
                    assert_eq!(got, rows[id], "{name} {id:?}");
                    // One row for each request, whoever asks.
                    let again = get_listing(&db, &scope, &memo, id).await.unwrap().unwrap();
                    assert!(Arc::ptr_eq(&row, &again));
                }
            }
            let teacher = answer(is_teacher_listing(&db, &scope, &memo, id).await);
            assert_eq!(teacher, want["teacher"], "{name} {id:?}");
            asked += 1;
        }
    }
    assert_eq!(asked, 4 * 87);

    // As `cache()`: the answer of a request stays, the next request reads anew.
    let edition = EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: vec!["desk@example.test".to_owned()],
        allowed_emails: Vec::new(),
        visa_emails: Vec::new(),
        trip_emails: Vec::new(),
    };
    let scope = EditionScope::new(db.clone(), &edition);
    let memo = ListingMemo::new(RequestMemo::new());
    let clone = memo.clone();
    let (a, b) = tokio::join!(
        get_listing(&db, &scope, &memo, "plain-active"),
        get_listing(&db, &scope, &clone, "plain-active")
    );
    assert!(Arc::ptr_eq(&a.unwrap().unwrap(), &b.unwrap().unwrap()));
    assert!(
        is_listing_viewable(&db, &scope, &memo, "plain-active")
            .await
            .unwrap()
    );
    sqlx::query(r#"UPDATE "Listing" SET status = 'held' WHERE id = 'plain-active'"#)
        .execute(&mut admin)
        .await
        .unwrap();
    assert!(
        is_listing_viewable(&db, &scope, &memo, "plain-active")
            .await
            .unwrap()
    );
    let next = ListingMemo::new(RequestMemo::new());
    assert!(
        !is_listing_viewable(&db, &scope, &next, "plain-active")
            .await
            .unwrap()
    );
}
