//! Compared with recordings of the TypeScript, `oracle/pure.ts` and `oracle/db.ts`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use eno_db::{Db, DbConfig, RoleCheck};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const FILES: [&str; 3] = [
    include_str!("../tests/fixtures/shared-lib-51-serialize-1.json"),
    include_str!("../tests/fixtures/shared-lib-51-serialize-2.json"),
    include_str!("../tests/fixtures/shared-lib-51-serialize-3.json"),
];

#[derive(Deserialize)]
struct Fixture {
    now: i64,
    parse: Vec<(Option<String>, String)>,
    categories: Vec<Category>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Category {
    slug: String,
    description: Option<String>,
    out: Value,
}

#[derive(Deserialize)]
struct Case {
    row: Value,
    says: Says,
    /// The JSON text, or `throws`.
    card: String,
    listing: String,
    feed: String,
    rental: String,
}

/// What the rules of other files answered.
#[derive(Deserialize)]
struct Says {
    unit: String,
    sponsored: bool,
    partner: bool,
    unrated: bool,
    listed: i64,
    avatar: Option<String>,
    proof: Option<Vec<String>>,
    subjects: Option<Vec<String>>,
    focus: Option<f64>,
    home: Option<Value>,
}

/// `SHARED_LIB_51_FULL`: the whole recording, `oracle/full/serialize.json.gz` unpacked.
fn fixtures() -> Vec<Fixture> {
    let full =
        std::env::var("SHARED_LIB_51_FULL").map(|path| std::fs::read_to_string(path).unwrap());
    let files = FILES.into_iter().chain(full.as_deref().ok());
    files
        .map(|file| serde_json::from_str(file).unwrap())
        .collect()
}

fn at(millis: i64) -> DbTime {
    DbTime::from_millis(millis).unwrap()
}

/// Reads a recorded row, times as milliseconds.
struct Cells<'a>(&'a Value);

impl Cells<'_> {
    fn some(&self, key: &str) -> Option<&Value> {
        let cell = self.0.get(key).unwrap_or_else(|| panic!("no {key}"));
        Some(cell).filter(|cell| !cell.is_null())
    }
    fn text(&self, key: &str) -> String {
        self.words(key).unwrap()
    }
    fn words(&self, key: &str) -> Option<String> {
        self.some(key).map(|v| v.as_str().unwrap().to_owned())
    }
    fn float(&self, key: &str) -> Option<f64> {
        self.some(key).map(|v| v.as_f64().unwrap())
    }
    fn int(&self, key: &str) -> Option<i32> {
        self.some(key)
            .map(|v| i32::try_from(v.as_i64().unwrap()).unwrap())
    }
    fn yes(&self, key: &str) -> bool {
        self.some(key).unwrap().as_bool().unwrap()
    }
    fn time(&self, key: &str) -> Option<DbTime> {
        self.some(key).map(|v| at(v.as_i64().unwrap()))
    }
    fn of(&self, key: &str) -> Cells<'_> {
        Cells(self.0.get(key).unwrap())
    }
    fn category(&self) -> CategoryBits {
        let c = self.of("category");
        CategoryBits {
            id: c.text("id"),
            name: c.text("name"),
            name_vi: c.text("nameVi"),
            slug: c.text("slug"),
            icon: c.text("icon"),
            color: c.text("color"),
        }
    }
}

fn card_row(row: &Value) -> CardRow {
    let r = Cells(row);
    let s = r.of("seller");
    CardRow {
        seller_id: r.text("sellerId"),
        id: r.text("id"),
        title: r.text("title"),
        title_vi: r.words("titleVi"),
        price: r.float("price").unwrap(),
        price_unit: r.text("priceUnit"),
        currency: r.text("currency"),
        negotiable: r.yes("negotiable"),
        previous_price: r.float("previousPrice"),
        price_drop_at: r.time("priceDropAt"),
        urgent_until: r.time("urgentUntil"),
        location: r.text("location"),
        district: r.words("district"),
        city: r.text("city"),
        lat: r.float("lat"),
        lng: r.float("lng"),
        images: r.text("images"),
        video: r.words("video"),
        building_key: r.words("buildingKey"),
        subcategory_slug: r.words("subcategorySlug"),
        brand_slug: r.words("brandSlug"),
        model: r.words("model"),
        condition: r.words("condition"),
        market_position: r.words("marketPosition"),
        verified: r.yes("verified"),
        posted_at: r.time("postedAt").unwrap(),
        saved_count: r.int("savedCount").unwrap(),
        contact_count: r.int("contactCount").unwrap(),
        created_at: r.time("createdAt").unwrap(),
        affiliate_url: r.words("affiliateUrl"),
        listing_type: r.text("listingType"),
        attributes: r.words("attributes"),
        identity_mark_notice: r.words("identityMarkNotice"),
        facet_tokens: r.words("facetTokens"),
        area_m2: r.float("areaM2"),
        category: r.category(),
        seller: CardSellerRow {
            trust_score: s.int("trustScore").unwrap(),
            official_partner: s.yes("officialPartner"),
            owner_id: s.words("ownerId"),
            owner_account_type: s.some("owner").and_then(|o| Cells(o).words("accountType")),
        },
    }
}

fn listing_row(row: &Value) -> ListingRow {
    let r = Cells(row);
    let s = r.of("seller");
    ListingRow {
        id: r.text("id"),
        title: r.text("title"),
        title_vi: r.words("titleVi"),
        description: r.text("description"),
        description_vi: r.words("descriptionVi"),
        price: r.float("price").unwrap(),
        price_unit: r.text("priceUnit"),
        currency: r.text("currency"),
        negotiable: r.yes("negotiable"),
        previous_price: r.float("previousPrice"),
        affiliate_url: r.words("affiliateUrl"),
        affiliate_discount_code: r.words("affiliateDiscountCode"),
        affiliate_discount_percent: r.int("affiliateDiscountPercent"),
        price_drop_at: r.time("priceDropAt"),
        urgent_until: r.time("urgentUntil"),
        location: r.text("location"),
        district: r.words("district"),
        city: r.text("city"),
        lat: r.float("lat"),
        lng: r.float("lng"),
        condition: r.words("condition"),
        images: r.text("images"),
        video: r.words("video"),
        category_id: r.text("categoryId"),
        subcategory_slug: r.words("subcategorySlug"),
        listing_type: r.text("listingType"),
        brand_slug: r.words("brandSlug"),
        model: r.words("model"),
        seller_id: r.text("sellerId"),
        verified: r.yes("verified"),
        status: r.text("status"),
        availability_confirmed_at: r.time("availabilityConfirmedAt"),
        posted_at: r.time("postedAt").unwrap(),
        created_at: r.time("createdAt").unwrap(),
        views: r.int("views").unwrap(),
        saved_count: r.int("savedCount").unwrap(),
        contact_count: r.int("contactCount").unwrap(),
        featured: r.yes("featured"),
        attributes: r.words("attributes"),
        year: r.int("year"),
        mileage_km: r.int("mileageKm"),
        engine_l: r.float("engineL"),
        category: r.category(),
        seller: SellerRow {
            id: s.text("id"),
            name: s.text("name"),
            avatar_color: s.text("avatarColor"),
            avatar_url: s.words("avatarUrl"),
            rating: s.float("rating").unwrap(),
            review_count: s.int("reviewCount").unwrap(),
            verified_seller: s.yes("verifiedSeller"),
            official_partner: s.yes("officialPartner"),
            affiliate_discount_code: s.words("affiliateDiscountCode"),
            affiliate_discount_percent: s.int("affiliateDiscountPercent"),
            trust_tier: s.text("trustTier"),
            trust_score: s.int("trustScore").unwrap(),
            response_rate: s.int("responseRate").unwrap(),
            response_time: s.text("responseTime"),
            member_since: s.time("memberSince").unwrap(),
            owner_id: s.words("ownerId"),
        },
        owner: s.some("owner").map(|o| OwnerBits {
            account_type: Cells(o).words("accountType"),
            avatar_url: Cells(o).words("avatarUrl"),
        }),
    }
}

fn feed_row(row: &Value) -> FeedRow {
    let r = Cells(row);
    FeedRow {
        id: r.text("id"),
        title: r.text("title"),
        title_vi: r.words("titleVi"),
        description: r.text("description"),
        description_vi: r.words("descriptionVi"),
        price: r.float("price").unwrap(),
        currency: r.text("currency"),
        condition: r.words("condition"),
        images: r.text("images"),
        brand_slug: r.words("brandSlug"),
        model: r.words("model"),
        status: r.text("status"),
        subcategory_slug: r.words("subcategorySlug"),
        attributes: r.words("attributes"),
        facet_tokens: r.words("facetTokens"),
        category_slug: r.of("category").text("slug"),
        category_name: r.of("category").text("name"),
    }
}

fn rental_row(row: &Value) -> RentalFeedRow {
    let r = Cells(row);
    RentalFeedRow {
        id: r.text("id"),
        title: r.text("title"),
        title_vi: r.words("titleVi"),
        description: r.text("description"),
        price: r.float("price").unwrap(),
        price_unit: r.text("priceUnit"),
        currency: r.text("currency"),
        images: r.text("images"),
        seller_id: r.text("sellerId"),
        status: r.text("status"),
        subcategory_slug: r.words("subcategorySlug"),
        attributes: r.words("attributes"),
        city: r.text("city"),
        district: r.words("district"),
        area_m2: r.float("areaM2"),
    }
}

/// As `oracle/pure.ts` writes an answer.
fn written<T: serde::Serialize>(answer: Result<T, BadImages>) -> String {
    answer.map_or_else(|_| "throws".into(), |a| json::stringify(&a).unwrap())
}

/// This file's part, with the recorded answers of the other files.
#[test]
fn writes_what_typescript_writes() {
    let mut count = 0;
    for Fixture { now, cases, .. } in fixtures() {
        for Case {
            row,
            says,
            card,
            listing,
            ..
        } in cases
        {
            let shown = Shown {
                price_unit: says.unit,
                sponsored: says.sponsored,
                partner: says.partner,
                unrated: says.unrated,
                listed: at(says.listed),
            };
            let facts = CardFacts {
                teacher_proof: says.proof,
                teacher_subjects: says.subjects,
                photo_focus_y: says.focus,
                home: says.home,
            };
            let l = card_row(&row);
            let got = stored_images(&l.images)
                .map(|images| super::card(&l, at(now), images, shown.clone(), facts));
            assert_eq!(written(got), card, "{row}");
            let l = listing_row(&row);
            let got = super::listing(&l, at(now), shown, says.avatar);
            assert_eq!(written(got), listing, "{row}");
            count += 1;
        }
    }
    assert!(count >= 30);
    eprintln!("{count} rows compared");
}

#[test]
fn feeds_and_small_things_as_in_typescript() {
    for Fixture {
        parse,
        categories,
        cases,
        ..
    } in fixtures()
    {
        for (text, out) in parse {
            let got = safe_parse(text.as_deref());
            let got = got.map_or_else(|| "fallback".into(), |v| json::stringify(&v).unwrap());
            assert_eq!(got, out, "{text:?}");
        }
        for Category {
            slug,
            description,
            out,
        } in categories
        {
            let got = serialize_category_basic(&CategoryRow {
                id: "c".into(),
                name: "N".into(),
                name_vi: "V".into(),
                slug,
                icon: "i".into(),
                color: "sky".into(),
                description,
            });
            let got = serde_json::json!({
                "id": got.id, "name": got.name, "nameVi": got.name_vi, "slug": got.slug, "icon": got.icon, "color": got.color,
                "description": got.description, "verifiedCount": got.verified_count,
            });
            assert_eq!(got, out);
        }
        for Case {
            row, feed, rental, ..
        } in cases
        {
            let before = feed_row(&row);
            let after = serialize_feed_listing(before.clone());
            if let Ok(after) = &after {
                // Nothing but the pictures has changed.
                let same = SerializedFeedListing {
                    images: after.images.clone(),
                    ..rebuilt(before)
                };
                assert!(*after == same, "{row}");
            }
            assert_eq!(written(after.map(|l| l.images)), feed, "{row}");
            let got = serialize_rental_feed_listing(rental_row(&row));
            assert_eq!(json::stringify(&got.images).unwrap(), rental, "{row}");
            assert_eq!(
                (got.id, got.price, got.area_m2),
                (
                    Cells(&row).text("id"),
                    Cells(&row).float("price").unwrap(),
                    Cells(&row).float("areaM2")
                )
            );
        }
    }
}

fn rebuilt(mut row: FeedRow) -> SerializedFeedListing {
    row.images.clear();
    serialize_feed_listing(row).unwrap()
}

#[test]
fn a_row_prints_nothing_private() {
    let row = fixtures().remove(0).cases.remove(0).row;
    let id = Cells(&row).text("id");
    assert_eq!(
        format!("{:?}", card_row(&row)),
        format!("CardRow {{ id: {id:?}, .. }}")
    );
    assert!(!format!("{:?}", listing_row(&row)).contains("owner"));
}

/// A person's shop without a picture shows its owner's photo. The rule itself is another file's; this holds the order it is asked in.
#[test]
fn the_owner_lends_a_photo_as_in_typescript() {
    let mut lent = 0;
    for case in fixtures().into_iter().flat_map(|file| file.cases) {
        let l = listing_row(&case.row);
        let own = l.seller.avatar_url.clone().filter(|own| !own.is_empty());
        let owner = l.owner.as_ref().map(OwnerBits::photo_and_type);
        let photo = match owner {
            Some((photo, Some("individual"))) if own.is_none() => photo,
            _ => None,
        };
        lent += usize::from(photo.is_some_and(|photo| !photo.is_empty()));
        let shown = own.or(photo.map(str::to_owned));
        assert_eq!(shown, case.says.avatar, "{}", case.row);
    }
    assert!(lent > 0);
}

/// The same recording through the real rules of the other files.
#[test]
fn with_the_rules_of_the_other_files() {
    for Fixture { now, cases, .. } in fixtures() {
        for case in cases {
            let card = serialize_listing_card(&card_row(&case.row), at(now));
            assert_eq!(written(card), case.card, "{}", case.row);
            let listing = serialize_listing(&listing_row(&case.row), at(now));
            assert_eq!(written(listing), case.listing, "{}", case.row);
        }
    }
}

#[derive(Deserialize)]
struct Rows {
    clear: Vec<String>,
    sql: Vec<String>,
    card: Vec<Value>,
    listing: Vec<Value>,
    feed: Vec<Value>,
    rental: Vec<Value>,
}

/// `SHARED_LIB_51_DB="$(fleetdb shared-lib-51)"`. The database is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn reads_the_rows_prisma_reads() {
    let url = std::env::var("SHARED_LIB_51_DB").expect("SHARED_LIB_51_DB");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    // The tests of this unit share the database: one at a time, until this connection closes.
    sqlx::raw_sql("SELECT pg_advisory_lock(51)")
        .execute(&mut admin)
        .await
        .unwrap();
    let rows: Rows =
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-51-rows.json")).unwrap();
    for sql in rows.clear.iter().chain(&rows.sql) {
        sqlx::raw_sql(AssertSqlSafe(sql.clone()))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let db = Db::connect(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off))
        .await
        .unwrap();
    let sql = |columns, from| AssertSqlSafe(format!("SELECT {columns} FROM {from} ORDER BY l.id"));

    let cards: Vec<CardRow> = sqlx::query_as(sql(CARD_COLUMNS, LISTING_FROM))
        .fetch_all(&db)
        .await
        .unwrap();
    assert!(cards == rows.card.iter().map(card_row).collect::<Vec<_>>());
    assert_eq!(cards.len(), 3);
    let listings: Vec<ListingRow> = sqlx::query_as(sql(LISTING_COLUMNS, LISTING_FROM))
        .fetch_all(&db)
        .await
        .unwrap();
    assert!(listings == rows.listing.iter().map(listing_row).collect::<Vec<_>>());
    let feed: Vec<FeedRow> = sqlx::query_as(sql(FEED_COLUMNS, FEED_FROM))
        .fetch_all(&db)
        .await
        .unwrap();
    assert!(feed == rows.feed.iter().map(feed_row).collect::<Vec<_>>());
    let rental: Vec<RentalFeedRow> = sqlx::query_as(sql(RENTAL_FEED_COLUMNS, r#""Listing" l"#))
        .fetch_all(&db)
        .await
        .unwrap();
    assert!(rental == rows.rental.iter().map(rental_row).collect::<Vec<_>>());
}

/// The home page's lists read every column of the others but one, which its login has no right on.
#[test]
fn a_rail_leaves_out_the_owners_photo_and_a_shelf_the_teachers_mark() {
    for (whole, less, column, name) in [
        (
            LISTING_COLUMNS,
            RAIL_COLUMNS,
            r#"p."avatarUrl""#,
            r#" AS "owner.avatarUrl""#,
        ),
        (
            CARD_COLUMNS,
            SHELF_COLUMNS,
            r#"l."identityMarkNotice""#,
            r#" AS "identityMarkNotice""#,
        ),
    ] {
        assert!(whole.contains(column) && !less.contains(column));
        assert!(less.contains(&format!("NULL::text{name}")));
        let same = whole.replacen(column, "NULL::text", 1);
        assert_eq!(same.replace(name, ""), less.replace(name, ""));
    }
}
