//! Expected values were written by the TypeScript (`oracle/x.ts` of the unit): the real loader with the real edition scope,
//! province match, store and builder, over listing rows held in memory and the two tables in a throwaway Postgres.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use eno_base::edition::{Edition, EditionConfig};
use eno_db::{DbConfig, RoleCheck};
use js_compat::json;
use sqlx::{Connection, PgConnection};

use super::*;

const CASES: [&str; 5] = [
    include_str!("../tests/fixtures/rent_reference_load_open_1.jsonl"),
    include_str!("../tests/fixtures/rent_reference_load_open_2.jsonl"),
    include_str!("../tests/fixtures/rent_reference_load_open_3.jsonl"),
    include_str!("../tests/fixtures/rent_reference_load_open_4.jsonl"),
    include_str!("../tests/fixtures/rent_reference_load_allowed_1.jsonl"),
];

fn cases() -> Vec<Value> {
    let cases: Vec<Value> = CASES
        .iter()
        .flat_map(|f| f.lines())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(cases.len(), 10);
    cases
}

fn part<T: serde::de::DeserializeOwned>(case: &Value, key: &str) -> T {
    serde_json::from_value(case[key].clone()).unwrap()
}

#[test]
fn images_parse_as_typescript_parses_them() {
    assert!(parse_images(None).is_empty());
    for line in include_str!("../tests/fixtures/rent_index_load_images.jsonl").lines() {
        let (input, want): (String, Vec<String>) = serde_json::from_str(line).unwrap();
        assert_eq!(parse_images(Some(&input)), want, "{input:?}");
    }
}

/// The database tests share one database: one at a time.
static DATABASE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `ENO_RENT_REFERENCE_LOAD_DB="$(fleetdb <name>)"`: it is emptied.
async fn database() -> (Db, PgConnection) {
    let url = std::env::var("ENO_RENT_REFERENCE_LOAD_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let admin = PgConnection::connect(&url).await.unwrap();
    (db, admin)
}

async fn run(admin: &mut PgConnection, sql: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(admin)
        .await
        .unwrap();
}

async fn seed(admin: &mut PgConnection, world: &Value) {
    run(
        admin,
        r#"TRUNCATE "Listing", "Seller", "Category", "Profile" CASCADE"#,
    )
    .await;
    let inserts = [
        (
            "categories",
            r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color)
               SELECT id, slug, slug, slug, 'i', 'c' FROM jsonb_to_recordset($1::jsonb) AS x(id text, slug text)"#,
        ),
        (
            "sellers",
            r#"WITH x AS (SELECT *, gen_random_uuid() AS owner FROM jsonb_to_recordset($1::jsonb)
                              AS x(id text, name text, "officialPartner" bool, email text)),
                    p AS (INSERT INTO "Profile" (id, email, "unsubscribeToken", "updatedAt")
                          SELECT owner, email, owner::text, now() FROM x WHERE email IS NOT NULL)
               INSERT INTO "Seller" (id, name, "officialPartner", "ownerId")
               SELECT id, name, "officialPartner", CASE WHEN email IS NOT NULL THEN owner END FROM x"#,
        ),
        (
            "listings",
            r#"INSERT INTO "Listing" (id, title, description, price, "priceUnit", currency, "listingType", "subcategorySlug",
                   district, "areaM2", "sellerId", attributes, images, city, location, status, verified, "categoryId",
                   "affiliateUrl", "postedAt", "updatedAt")
               SELECT id, 't', 'd', price, "priceUnit", currency, "listingType", "subcategorySlug", district, "areaM2", "sellerId",
                   attributes, images, city, location, status, verified, "categoryId", "affiliateUrl", "postedAt", now()
                 FROM jsonb_to_recordset($1::jsonb) AS x(id text, price float8, "priceUnit" text, currency text, "listingType" text,
                   "subcategorySlug" text, district text, "areaM2" float8, "sellerId" text, attributes text, images text, city text,
                   location text, status text, verified bool, "categoryId" text, "affiliateUrl" text, "postedAt" timestamp)"#,
        ),
    ];
    for (name, sql) in inserts {
        sqlx::query(sql)
            .bind(world[name].to_string())
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

/// The scope as the recording's environment made it.
fn edition(db: &Db, allowed: bool) -> EditionScope {
    let owned = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let config = EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: owned(&["desk@example.com"]),
        allowed_emails: if allowed {
            owned(&["partner@example.com", "second@example.com"])
        } else {
            Vec::new()
        },
        visa_emails: Vec::new(),
        trip_emails: Vec::new(),
    };
    EditionScope::new(db.clone(), &config)
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_reads_as_typescript() {
    let _one = DATABASE.lock().await;
    let (db, mut admin) = database().await;
    let mut candidates_seen = 0;
    for (n, case) in cases().iter().enumerate() {
        seed(&mut admin, &case["world"]).await;
        let scope = edition(&db, part(case, "allowed"));
        let memo = RequestMemo::new();
        let listing_scope = scope.scoped_listing(Some(&memo), false).await.unwrap();

        let rows = read_rows(&db, &listing_scope).await.unwrap();
        let want: Vec<RefInputRow> = part(case, "input");
        assert_eq!(rows, want, "case {n}");

        // The candidates are the TypeScript's: choosing them is the rent index's work.
        let candidates: Vec<String> = part(case, "candidates");
        candidates_seen += candidates.len();
        let photos = read_photos(&db, &scope, Some(&memo), &candidates)
            .await
            .unwrap();
        let want: HashMap<String, Vec<String>> = part(case, "photos");
        assert_eq!(photos, want, "case {n}");

        let ids = partner_ids(&rows);
        assert_eq!(ids, part::<Vec<String>>(case, "asked"), "case {n}");
        let partners = read_partners(&db, &ids).await.unwrap();
        let want: HashMap<String, String> = part(case, "partners");
        assert_eq!(partners, want, "case {n}");

        // Asked for every listing, the photo read keeps to the scope and to nothing else.
        let listings = case["world"]["listings"].as_array().unwrap();
        let every: Vec<String> = listings.iter().map(|l| part(l, "id")).collect();
        let all = read_photos(&db, &scope, None, &every).await.unwrap();
        let seller = listing_scope.seller.as_ref().unwrap();
        let inside = listings.iter().filter(|l| {
            let id: String = part(l, "sellerId");
            !seller.not_in.as_ref().unwrap().contains(&id)
                && seller.r#in.as_ref().is_none_or(|a| a.contains(&id))
                && l["categoryId"] != "cat-teachers"
        });
        assert_eq!(all.len(), inside.count(), "case {n}");
    }
    assert!(candidates_seen >= 20, "{candidates_seen}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn long_lists_are_read_in_chunks_and_a_failed_read_fails() {
    let _one = DATABASE.lock().await;
    let (db, mut admin) = database().await;
    seed(&mut admin, &cases()[0]["world"]).await;
    run(
        &mut admin,
        r#"INSERT INTO "Seller" (id, name, "officialPartner") SELECT 'many-' || n, ' Shop ' || n || ' ', true FROM generate_series(0, 12000) AS n;
           INSERT INTO "Listing" (id, title, description, price, images, city, location, "categoryId", "sellerId", "updatedAt")
           SELECT 'many-' || n, 't', 'd', 1, '["a"]', 'x', 'x', 'cat-goods', 'many-' || n, now() FROM generate_series(0, 12000) AS n"#,
    )
    .await;
    let ids: Vec<String> = (0..=12_000).map(|n| format!("many-{n}")).collect();
    let scope = edition(&db, false);
    let photos = read_photos(&db, &scope, None, &ids).await.unwrap();
    assert_eq!(photos.len(), 12_001);
    assert_eq!(photos["many-12000"], ["a"]);
    let asked: Vec<&str> = ids.iter().map(String::as_str).collect();
    let names = read_partners(&db, &asked).await.unwrap();
    assert_eq!(names.len(), 12_001);
    assert_eq!(names["many-12000"], "Shop 12000");

    // No desk: refused before any listing is read.
    run(&mut admin, r#"UPDATE "Profile" SET email = NULL"#).await;
    let failed = compute_reference_now(&db, &edition(&db, false), None, 0).await;
    assert!(matches!(failed, Err(LoadError::Scope(ScopeError::Desk(_)))));

    run(
        &mut admin,
        r#"UPDATE "Profile" SET email = 'desk@example.com' WHERE id = (SELECT "ownerId" FROM "Seller" WHERE id = 'desk');
           ALTER TABLE "Listing" RENAME TO "Away""#,
    )
    .await;
    let failed = compute_reference_now(&db, &edition(&db, false), None, 0).await;
    run(&mut admin, r#"ALTER TABLE "Away" RENAME TO "Listing""#).await;
    assert!(matches!(failed, Err(LoadError::Db(_))));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_stored_revisions_are_read_as_typescript_reads_them() {
    let _one = DATABASE.lock().await;
    let (db, mut admin) = database().await;
    run(
        &mut admin,
        "DROP TABLE IF EXISTS rent_reference_approval, rent_reference_revision, away",
    )
    .await;
    for line in include_str!("../tests/fixtures/rent_reference_ddl.jsonl").lines() {
        let step: String = serde_json::from_str(line).unwrap();
        run(&mut admin, &step).await;
    }
    let mut steps = 0;
    for line in include_str!("../tests/fixtures/rent_reference_load_stored_1.jsonl").lines() {
        let step: Value = serde_json::from_str(line).unwrap();
        for sql in part::<Vec<String>>(&step, "sql") {
            run(&mut admin, &sql).await;
        }
        let public = load_public_reference(&db).await;
        assert_eq!(
            json::stringify(&public).unwrap(),
            step["public"].as_str().unwrap(),
            "step {steps}"
        );
        let preview = match load_preview_reference(&db).await {
            Ok(preview) => json::stringify(&preview).unwrap(),
            Err(_) => "throws".to_owned(),
        };
        assert_eq!(preview, step["preview"].as_str().unwrap(), "step {steps}");
        steps += 1;
    }
    assert_eq!(steps, 10);
}

/// Every case, or those without a district. Answers how many were compared.
async fn compare_aggregates(districts: bool) -> usize {
    let _one = DATABASE.lock().await;
    let (db, mut admin) = database().await;
    let mut compared = 0;
    for (n, case) in cases().iter().enumerate() {
        if part::<bool>(case, "districts") && !districts {
            continue;
        }
        seed(&mut admin, &case["world"]).await;
        let scope = edition(&db, part(case, "allowed"));
        let aggregate = compute_reference_now(&db, &scope, None, part(case, "now"))
            .await
            .unwrap();
        assert_eq!(
            json::stringify(&aggregate.to_value()).unwrap(),
            case["aggregate"].as_str().unwrap(),
            "case {n}"
        );
        compared += 1;
    }
    compared
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_aggregate_as_typescript() {
    assert_eq!(compare_aggregates(false).await, 7);
}

/// A district asks `text_matches` (shared:lib#10), `todo!()` today.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_aggregate_with_districts_and_cross_posts() {
    assert_eq!(compare_aggregates(true).await, 10);
}
