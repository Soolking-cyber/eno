use super::*;
use eno_db::{DbConfig, RoleCheck};
use serde_json::Value;

/// A number of a fixture, written as text so that no digit is lost.
fn year(v: &Value) -> Option<f64> {
    v.as_str().map(number::from_text)
}

#[test]
fn segments_as_the_typescript_makes_them() {
    let mut lines = 0;
    for line in include_str!("../tests/fixtures/price_segment.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let got = listing_segment(
            case["c"].as_str(),
            case["s"].as_str(),
            case["k"].as_str(),
            year(&case["y"]),
        );
        assert_eq!(got.as_deref(), case["out"].as_str(), "{line}");
        lines += 1;
    }
    assert!(lines > 300);
}

#[test]
fn picks_the_band_the_typescript_picks() {
    let (mut lines, mut bands) = (0, 0);
    for line in include_str!("../tests/fixtures/price_pick.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let rows: Vec<PriceStatRow> = case["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| PriceStatRow {
                brand_slug: r[0].as_str().unwrap().into(),
                model: r[1].as_str().unwrap().into(),
                n: r[2].as_i64().unwrap(),
                p25: r[3].as_i64().unwrap(),
                median: r[4].as_i64().unwrap(),
                p75: r[5].as_i64().unwrap(),
            })
            .collect();
        let got = pick_price_band(
            &rows,
            case["brand"].as_str(),
            case["model"].as_str(),
            case["key"].as_str(),
        );
        bands += usize::from(got.is_some());
        assert_eq!(
            json::stringify(&got).unwrap(),
            case["out"].as_str().unwrap(),
            "{line}"
        );
        lines += 1;
    }
    assert!(lines > 300 && bands > 20);
}

fn text_of(v: &Value) -> Option<&str> {
    v.as_str()
}

type Stat = (String, String, String, i32, i32, i32, i32);

async fn stats(db: &Db) -> Vec<Stat> {
    sqlx::query_as(
        r#"SELECT "brandSlug", model, segment, n, p25, median, p75 FROM "PriceStat" ORDER BY 1, 2, 3"#,
    )
    .fetch_all(db)
    .await
    .unwrap()
}

fn expected(rows: &Value) -> Vec<Stat> {
    serde_json::from_value(rows.clone()).unwrap()
}

/// The login that asks: `ENO_TEST_ROLE_DB`, one with the rights of `oracle/grants.patch` only, or the owner.
async fn asking() -> Db {
    let url = std::env::var("ENO_TEST_ROLE_DB")
        .or_else(|_| std::env::var("ENO_TEST_DB"))
        .unwrap();
    assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"));
    Db::connect(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off))
        .await
        .unwrap()
}

/// Every message logged by this module.
#[derive(Clone, Default)]
struct Log(std::sync::Arc<std::sync::Mutex<String>>);

impl tracing::field::Visit for Log {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0
            .lock()
            .unwrap()
            .push_str(&format!("{field}={value:?} "));
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target().starts_with("eno_listings::price_stat")
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        event.record(&mut self.clone());
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// A failed read is no band, as in TypeScript, but it leaves a line. No connection can be made to this address.
#[tokio::test]
async fn a_failed_read_is_logged() {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:1/none")
        .unwrap()
        .role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let log = Log::default();
    let _logging = tracing::subscriber::set_default(log.clone());
    let band = read_price_band(&db, "a/b|any", None, None, Some("*")).await;
    assert_eq!(band, None);
    let lines = log.0.lock().unwrap().clone();
    assert!(lines.contains("[price-stat] band lookup"), "{lines:?}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_database_answers_as_it_does_to_the_typescript() {
    let url = std::env::var("ENO_TEST_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let db = Db::connect(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off))
        .await
        .unwrap();
    let asking = asking().await;
    let mut doc: std::collections::HashMap<String, Vec<Value>> = Default::default();
    for line in include_str!("../tests/fixtures/price_stat_db.jsonl").lines() {
        let (key, value): (String, Value) = serde_json::from_str(line).unwrap();
        doc.entry(key).or_default().push(value);
    }

    // The same rows as the TypeScript had.
    for statement in [
        r#"DELETE FROM "PriceStat""#,
        r#"DELETE FROM "Listing""#,
        r#"DELETE FROM "Category""#,
        r#"DELETE FROM "Seller""#,
    ] {
        sqlx::query(statement)
            .execute(db.one_write())
            .await
            .unwrap();
    }
    for s in &doc["sellers"] {
        sqlx::query(r#"INSERT INTO "Seller"(id, name) VALUES ($1, $1)"#)
            .bind(text_of(s))
            .execute(db.one_write())
            .await
            .unwrap();
    }
    for c in &doc["categories"] {
        sqlx::query(
            r#"INSERT INTO "Category"(id, slug, name, "nameVi", icon, color) VALUES ($1, $1, $1, $1, $1, $1)"#,
        )
        .bind(text_of(c))
        .execute(db.one_write())
        .await
        .unwrap();
    }
    for l in &doc["listings"] {
        sqlx::query(
            r#"INSERT INTO "Listing"(id, title, description, price, location, city, images, "categoryId", "sellerId", "updatedAt", "subcategorySlug", condition, attributes, "brandSlug", model, year, status, verified, "listingType", currency)
            VALUES ($1, $1, '', $2, '', '', '[]', $3, $4, now(), $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)"#,
        )
        .bind(text_of(&l["id"]))
        .bind(l["price"].as_f64())
        .bind(text_of(&l["category"]))
        .bind(text_of(&l["seller"]))
        .bind(text_of(&l["sub"]))
        .bind(text_of(&l["condition"]))
        .bind(text_of(&l["attributes"]))
        .bind(text_of(&l["brandSlug"]))
        .bind(text_of(&l["model"]))
        .bind(l["year"].as_i64().map(|y| i32::try_from(y).unwrap()))
        .bind(text_of(&l["status"]))
        .bind(l["verified"].as_bool())
        .bind(text_of(&l["listingType"]))
        .bind(text_of(&l["currency"]))
        .execute(db.one_write())
        .await
        .unwrap();
    }

    let segments: Vec<(String, Option<String>)> = sqlx::query_as(concat!(
        r#"SELECT l.id, "#,
        segment_sql!(),
        r#" FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId""#
    ))
    .fetch_all(&asking)
    .await
    .unwrap();
    assert_eq!(segments.len(), doc["segments"].len());
    for row in &doc["segments"] {
        let got = segments
            .iter()
            .find(|s| Some(s.0.as_str()) == text_of(&row[0]));
        assert_eq!(got.unwrap().1.as_deref(), text_of(&row[1]), "{row}");
    }
    let eligible: Vec<(String,)> = sqlx::query_as(concat!(
        r#"SELECT l.id FROM "Listing" l WHERE "#,
        eligible_sql!(),
        " ORDER BY 1"
    ))
    .fetch_all(&asking)
    .await
    .unwrap();
    let eligible: Vec<&str> = eligible.iter().map(|e| e.0.as_str()).collect();
    let want: Vec<&str> = doc["eligible"].iter().filter_map(Value::as_str).collect();
    assert_eq!(eligible, want);

    // The allow-map is `price-fallback`'s; here it is the one the TypeScript built.
    let map: Vec<FallbackMapRow> =
        serde_json::from_str(doc["mapRows"][0].as_str().unwrap()).unwrap();
    for case in &doc["upserts"] {
        let scope = ListingSellerScope {
            allow: serde_json::from_value(case["allow"].clone()).unwrap(),
            deny: serde_json::from_value(case["deny"].clone()).unwrap(),
        };
        sqlx::query(r#"DELETE FROM "PriceStat""#)
            .execute(db.one_write())
            .await
            .unwrap();
        for run in ["written", "again"] {
            let written = upsert_fallback_rows(asking.one_write(), &map, &scope)
                .await
                .unwrap();
            assert_eq!(Some(written), case[run].as_u64(), "{scope:?}");
            assert_eq!(stats(&db).await, expected(&case["rows"]), "{scope:?}");
        }
    }

    // The read side, over the rows the TypeScript read.
    sqlx::query(r#"DELETE FROM "PriceStat""#)
        .execute(db.one_write())
        .await
        .unwrap();
    for row in &doc["seeded"] {
        let r: Stat = serde_json::from_value(row.clone()).unwrap();
        sqlx::query(
            r#"INSERT INTO "PriceStat"("brandSlug", model, segment, n, p25, median, p75) VALUES ($1, $2, $3, $4, $5, $6, $7)"#,
        )
        .bind(r.0)
        .bind(r.1)
        .bind(r.2)
        .bind(r.3)
        .bind(r.4)
        .bind(r.5)
        .bind(r.6)
        .execute(db.one_write())
        .await
        .unwrap();
    }
    let mut bands = 0;
    for case in &doc["reads"] {
        let q = &case["q"];
        let query = PriceBandQuery {
            brand_slug: text_of(&q["brandSlug"]),
            model: text_of(&q["model"]),
            category_slug: text_of(&q["categorySlug"]),
            subcategory_slug: text_of(&q["subcategorySlug"]),
            listing_type: text_of(&q["listingType"]),
            condition: text_of(&q["condition"]),
            year: year(&q["year"]),
            attributes: None,
        };
        let got = match read_keys(&query) {
            Some((segment, brand, model)) => {
                read_price_band(&asking, &segment, brand, model, text_of(&case["key"])).await
            }
            None => None,
        };
        bands += usize::from(got.is_some());
        assert_eq!(
            json::stringify(&got).unwrap(),
            case["out"].as_str().unwrap(),
            "{case}"
        );
    }
    assert!(bands > 15);
}

/// The badges are set by a function of the database, which has the two conditions as text.
#[test]
fn the_function_for_the_badges_has_the_same_conditions() {
    let file = include_str!("../../../../scripts/rust-login-timers.sql");
    let (_, function) = file
        .split_once("FUNCTION public.set_price_badges()")
        .unwrap();
    let (function, _) = function.split_once("END $$;").unwrap();
    assert!(function.contains(&format!("AND {ELIGIBLE_SQL}\n")));
    assert!(function.contains(&format!("ps.segment = {SEGMENT_SQL}\n")));
    assert!(function.contains(&format!("ps.p25::bigint * {PRICE_STAT_MAX_SPREAD};")));
}
