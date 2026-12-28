//! Expected values were written by the TypeScript (`oracle/` of the unit): the real `loadRentIndex` with the real edition scope,
//! province match and rules, over rows held in memory.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use eno_core::edition_scope::{DeskResolutionError, SellerFilter};
use eno_db::{DbConfig, RoleCheck};
use sqlx::{Connection, PgConnection};
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn images_parse_as_typescript_parses_them() {
    for line in include_str!("../tests/fixtures/rent_index_load_images.jsonl").lines() {
        let (input, want): (String, Vec<String>) = serde_json::from_str(line).unwrap();
        assert_eq!(parse_images(&input), want, "{input:?}");
    }
}

/// A scope that cannot be resolved: the computation ends before it reaches the database.
struct NoDesk {
    calls: AtomicUsize,
    delay: Duration,
    panics: bool,
}

impl ScopeSource for NoDesk {
    fn listing_scope(&self) -> BoxFuture<'_, Result<ListingScope, ScopeError>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(self.delay).await;
            assert!(!self.panics, "a fault inside the computation");
            Err(refusal())
        })
    }
}

fn refusal() -> ScopeError {
    ScopeError::Desk(DeskResolutionError {
        detail: "no desk seller could be resolved".to_owned(),
        action: "serve a marketplace listing query",
    })
}

#[test]
fn the_log_line_says_what_is_refused_and_where_to_look() {
    assert_eq!(
        LoadError::from(refusal()).to_string(),
        "[edition] refusing to serve a marketplace listing query: no desk seller could be resolved. The visa/trip desk \
         must be excluded here — eno.vn is a licensed sàn TMĐT and may not surface e-visa or itinerary services — and the \
         desk could not be resolved. Check VISA_SHOP_OWNER_EMAIL and TRIP_DESK_OWNER_EMAIL in the deployed env, and that \
         the desk Profile rows exist."
    );
}

fn no_desk(delay_ms: u64, panics: bool) -> (RentIndexLoader, Arc<NoDesk>) {
    // Never connected: nothing is read.
    let config = DbConfig::new("postgresql://postgres@127.0.0.1:5571/none")
        .unwrap()
        .role_check(RoleCheck::Off);
    let scope = Arc::new(NoDesk {
        calls: AtomicUsize::new(0),
        delay: Duration::from_millis(delay_ms),
        panics,
    });
    (
        RentIndexLoader::new(Db::open(&config).unwrap(), scope.clone()),
        scope,
    )
}

fn ago(ms: u64) -> Instant {
    Instant::now()
        .checked_sub(Duration::from_millis(ms))
        .unwrap()
}

fn keep(loader: &RentIndexLoader, age_ms: u64) -> Arc<RentIndex> {
    let index = Arc::new(compute_rent_index(
        &[],
        &HashMap::new(),
        0.0,
        &HashMap::new(),
    ));
    loader.inner.state().cached = Some((ago(age_ms), index.clone()));
    index
}

fn is(got: &RentIndexLookup, want: &Arc<RentIndex>) -> bool {
    matches!(got, RentIndexLookup::Known(i) if Arc::ptr_eq(i, want))
}

async fn landed(loader: &RentIndexLoader) {
    while loader.inner.state().flight.is_some() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test]
async fn a_failed_cold_read_holds_for_a_minute() {
    let (loader, scope) = no_desk(0, false);
    for _ in 0..3 {
        let got = loader.load(StaleMode::ServeStale).await;
        assert!(matches!(got, RentIndexLookup::Unknown));
    }
    assert_eq!(scope.calls.load(Ordering::SeqCst), 1);
    loader.inner.state().failed_at = Some(ago(59_000));
    loader.load(StaleMode::WaitForFresh).await;
    assert_eq!(scope.calls.load(Ordering::SeqCst), 1);
    loader.inner.state().failed_at = Some(ago(60_000));
    loader.load(StaleMode::WaitForFresh).await;
    assert_eq!(scope.calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn cold_callers_share_one_computation() {
    let (loader, scope) = no_desk(20, false);
    let (a, b) = tokio::join!(
        loader.load(StaleMode::ServeStale),
        loader.load(StaleMode::WaitForFresh)
    );
    assert!(matches!(a, RentIndexLookup::Unknown));
    assert!(matches!(b, RentIndexLookup::Unknown));
    assert_eq!(scope.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_fresh_snapshot_reads_nothing_and_a_hold_comes_first() {
    let (loader, scope) = no_desk(0, false);
    let kept = keep(&loader, 86_399_000);
    assert!(is(&loader.load(StaleMode::WaitForFresh).await, &kept));
    assert_eq!(scope.calls.load(Ordering::SeqCst), 0);
    loader.inner.state().failed_at = Some(Instant::now());
    let got = loader.load(StaleMode::ServeStale).await;
    assert!(matches!(got, RentIndexLookup::Unknown));
}

#[tokio::test]
async fn a_stale_snapshot_survives_a_failed_refresh() {
    let (loader, scope) = no_desk(20, false);
    let kept = keep(&loader, 86_401_000);
    // Served at once, with the computation still under way; both kinds of reader join the one flight.
    assert!(is(&loader.load(StaleMode::ServeStale).await, &kept));
    assert!(loader.inner.state().flight.is_some());
    assert!(is(&loader.load(StaleMode::ServeStale).await, &kept));
    assert!(is(&loader.load(StaleMode::WaitForFresh).await, &kept));
    assert_eq!(scope.calls.load(Ordering::SeqCst), 1);
    assert!(loader.inner.state().failed_at.is_none());
    assert!(is(&loader.load(StaleMode::WaitForFresh).await, &kept));
    assert_eq!(scope.calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_dropped_caller_leaves_the_computation_running() {
    let (loader, scope) = no_desk(30, false);
    let raced = tokio::time::timeout(Duration::from_millis(1), loader.load(StaleMode::ServeStale));
    assert!(raced.await.is_err());
    landed(&loader).await;
    assert_eq!(scope.calls.load(Ordering::SeqCst), 1);
    assert!(loader.inner.state().failed_at.is_some());
}

#[tokio::test]
async fn a_panic_is_a_failed_read_not_a_stuck_one() {
    let (loader, _) = no_desk(0, true);
    let got = loader.load(StaleMode::ServeStale).await;
    assert!(matches!(got, RentIndexLookup::Unknown));
    assert!(loader.inner.state().flight.is_none());
    assert!(loader.inner.state().failed_at.is_some());
}

struct Fixed(ListingScope);

impl ScopeSource for Fixed {
    fn listing_scope(&self) -> BoxFuture<'_, Result<ListingScope, ScopeError>> {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

fn strings(v: &Value) -> Option<Vec<String>> {
    serde_json::from_value(v.clone()).unwrap()
}

/// Every number as a float, so that `3` and `3.0` are one.
fn floats(v: Value) -> Value {
    match v {
        Value::Number(n) => serde_json::json!(n.as_f64().unwrap()),
        Value::Array(a) => Value::Array(a.into_iter().map(floats).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, floats(v))).collect()),
        other => other,
    }
}

async fn seed(admin: &mut PgConnection, world: &Value) {
    let inserts = [
        (
            "categories",
            r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color)
               SELECT id, slug, slug, slug, 'i', 'c' FROM jsonb_to_recordset($1::jsonb) AS x(id text, slug text)"#,
        ),
        (
            "sellers",
            r#"INSERT INTO "Seller" (id, name, "officialPartner")
               SELECT id, name, "officialPartner" FROM jsonb_to_recordset($1::jsonb) AS x(id text, name text, "officialPartner" bool)"#,
        ),
        (
            "listings",
            r#"INSERT INTO "Listing" (id, title, description, price, "priceUnit", currency, "listingType", "subcategorySlug",
                   district, "areaM2", "sellerId", attributes, images, city, location, status, verified, "categoryId", "updatedAt")
               SELECT id, 't', 'd', price, "priceUnit", currency, "listingType", "subcategorySlug", district, "areaM2", "sellerId",
                   attributes, images, city, location, status, verified, "categoryId", now()
                 FROM jsonb_to_recordset($1::jsonb) AS x(id text, price float8, "priceUnit" text, currency text, "listingType" text,
                   "subcategorySlug" text, district text, "areaM2" float8, "sellerId" text, attributes text, images text, city text,
                   location text, status text, verified bool, "categoryId" text)"#,
        ),
    ];
    sqlx::raw_sql(r#"TRUNCATE "Listing", "Seller", "Category" CASCADE"#)
        .execute(&mut *admin)
        .await
        .unwrap();
    for (name, sql) in inserts {
        sqlx::query(sql)
            .bind(world[name].to_string())
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

/// The database tests share one database: one at a time.
static DATABASE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `ENO_RENT_INDEX_DB="$(fleetdb <name>)"`: it is emptied.
async fn database() -> (Db, PgConnection) {
    let url = std::env::var("ENO_RENT_INDEX_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let admin = PgConnection::connect(&url).await.unwrap();
    (db, admin)
}

/// Every recorded case: the three reads always, the whole snapshot for the cases without districts, or for all of them.
/// Answers how many snapshots were compared and how many cross-posts they hold.
async fn compare(db: &Db, admin: &mut PgConnection, districts_too: bool) -> (usize, f64) {
    let files = [
        include_str!("../tests/fixtures/rent_index_load_open_1.jsonl"),
        include_str!("../tests/fixtures/rent_index_load_open_2.jsonl"),
        include_str!("../tests/fixtures/rent_index_load_allowed.jsonl"),
        include_str!("../tests/fixtures/rent_index_load_cross.jsonl"),
    ];
    let (mut cases, mut snapshots, mut cross_posts) = (0, 0, 0.0);
    for line in files.iter().flat_map(|f| f.lines()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let world = &case["world"];
        seed(admin, world).await;
        let scope = ListingScope {
            seller: Some(SellerFilter {
                r#in: strings(&case["scope"]["in"]),
                not_in: strings(&case["scope"]["notIn"]),
            }),
            category_not: case["scope"]["categoryNot"].as_str().map(str::to_owned),
        };
        cases += 1;

        let rows = read_rows(db, &scope).await.unwrap();
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, strings(&case["rowIds"]).unwrap(), "case {cases}");
        let listings = world["listings"].as_array().unwrap();
        for row in &rows {
            let stored = listings
                .iter()
                .find(|l| l["id"] == row.id.as_str())
                .unwrap();
            let got = serde_json::to_value(row).unwrap();
            for (key, value) in got.as_object().unwrap() {
                assert_eq!(floats(value.clone()), floats(stored[key].clone()), "{key}");
            }
        }

        let candidates = strings(&case["candidates"]).unwrap();
        let mut photos = HashMap::new();
        read_photos(db, &scope, &candidates, &mut photos)
            .await
            .unwrap();
        let want: HashMap<String, Vec<String>> =
            serde_json::from_value(case["photos"].clone()).unwrap();
        assert_eq!(photos, want, "case {cases}");

        // Asked for every listing, the photo read keeps to the scope and to nothing else (not status, not category slug).
        let every: Vec<String> = listings
            .iter()
            .map(|l| l["id"].as_str().unwrap().to_owned())
            .collect();
        let mut all = HashMap::new();
        read_photos(db, &scope, &every, &mut all).await.unwrap();
        let seller = scope.seller.as_ref().unwrap();
        let inside = listings.iter().filter(|l| {
            let id = l["sellerId"].as_str().unwrap().to_owned();
            !seller.not_in.as_ref().unwrap().contains(&id)
                && seller.r#in.as_ref().is_none_or(|a| a.contains(&id))
                && l["categoryId"] != "cat-teachers"
        });
        assert_eq!(all.len(), inside.count(), "case {cases}");

        let partners = read_partners(db, &rows).await.unwrap();
        let want: HashMap<String, String> =
            serde_json::from_value(case["partners"].clone()).unwrap();
        assert_eq!(partners, want, "case {cases}");

        if !districts_too && rows.iter().any(|r| r.district.is_some()) {
            continue;
        }
        snapshots += 1;
        let loader = RentIndexLoader::new(db.clone(), Arc::new(Fixed(scope)));
        let RentIndexLookup::Known(index) = loader.load(StaleMode::ServeStale).await else {
            panic!("case {cases}");
        };
        cross_posts += index.excluded.get("crossPosted").copied().unwrap_or(0.0);
        let mut got = serde_json::to_value(index.as_ref()).unwrap();
        let at = got.as_object_mut().unwrap().shift_remove("computedAt");
        assert!(at.unwrap().as_str().unwrap().ends_with('Z'));
        assert_eq!(
            floats(got).to_string(),
            floats(case["index"].clone()).to_string(),
            "case {cases}"
        );
        assert_eq!(
            summary(&index, rows.len(), candidates.len(), 0),
            format!("{}, 0 ms", case["info"].as_str().unwrap())
        );

        // Stale: the old one at once; a waiting reader gets the new one.
        loader.inner.state().cached = Some((ago(86_401_000), index.clone()));
        tokio::time::sleep(Duration::from_millis(2)).await;
        assert!(is(&loader.load(StaleMode::ServeStale).await, &index));
        let RentIndexLookup::Known(next) = loader.load(StaleMode::WaitForFresh).await else {
            panic!("case {cases}");
        };
        assert!(next.computed_at > index.computed_at);
    }
    assert_eq!(cases, 12);
    (snapshots, cross_posts)
}

/// The rules ask `district_canonical::text_matches` (shared-lib-10) about a district. While that is `todo!()` this test
/// fails; afterwards it needs a database only.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_snapshot_with_districts_and_cross_posts() {
    let _one = DATABASE.lock().await;
    let (db, mut admin) = database().await;
    assert_eq!(compare(&db, &mut admin, true).await, (12, 12.0));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_reads_and_snapshot_as_typescript() {
    let _one = DATABASE.lock().await;
    let (db, mut admin) = database().await;
    let (snapshots, _) = compare(&db, &mut admin, false).await;
    assert!(snapshots >= 6, "{snapshots}");

    // More sellers than one `IN` list takes.
    sqlx::raw_sql(
        r#"INSERT INTO "Seller" (id, name, "officialPartner")
           SELECT 'many-' || n, ' Shop ' || n || ' ', true FROM generate_series(0, 12000) AS n"#,
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let many: Vec<RentRow> = (0..12_001)
        .map(|n| {
            let row =
                serde_json::json!({ "id": "r", "price": 1.0, "sellerId": format!("many-{n}") });
            serde_json::from_value(row).unwrap()
        })
        .collect();
    let names = read_partners(&db, &many).await.unwrap();
    assert_eq!(names.len(), 12_001);
    assert_eq!(names["many-12000"], "Shop 12000");

    // A failing read fails the whole snapshot.
    sqlx::raw_sql(r#"ALTER TABLE "Seller" RENAME TO "SellerAway""#)
        .execute(&mut admin)
        .await
        .unwrap();
    let scope = ListingScope {
        seller: None,
        category_not: None,
    };
    sqlx::raw_sql(
        r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color) VALUES ('z', 'z', 'z', 'zz', 'i', 'c')"#,
    )
    .execute(&mut admin)
    .await
    .unwrap();
    // Rows that name a member seller, so that the partner read is made.
    sqlx::raw_sql(r#"UPDATE "Listing" SET city = 'Ho Chi Minh', status = 'active', verified = true, district = NULL,
                       "sellerId" = 'm1', "categoryId" = (SELECT id FROM "Category" WHERE slug = 'rentals')"#)
        .execute(&mut admin)
        .await
        .unwrap();
    let loader = RentIndexLoader::new(db, Arc::new(Fixed(scope)));
    let got = loader.load(StaleMode::ServeStale).await;
    assert!(matches!(got, RentIndexLookup::Unknown));
    sqlx::raw_sql(r#"ALTER TABLE "SellerAway" RENAME TO "Seller""#)
        .execute(&mut admin)
        .await
        .unwrap();
}
