//! Recorded by `w/gap-pages-2/oracle/pure.ts` and `db.ts`, which run `resolve` and `load` as they stand in page.tsx.
#![allow(clippy::unwrap_used, clippy::panic)]

use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};
use js_compat::json::stringify;
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row as _};

use super::*;
use crate::{
    feed_diversity::{
        Diversifiable, GOODS_CATEGORY_SLUGS, GOODS_SEAT_ROWS, SHARED_SEAT_SELLERS,
        SHARED_SEAT_SUBCATEGORIES, SeatOptions, diversify_by_seller, is_second_hand_goods,
        merge_round_robin, split_repeated_covers,
    },
    feed_window::{Diversity, SeatRow, SellerRank},
    serialize::{CARD_COLUMNS, LISTING_FROM},
};

/// `GAP_PAGES_2_FULL`: a folder with the unpacked `oracle/full/*.jsonl.gz`.
fn lines(name: &str, part: &str) -> Vec<Value> {
    let full = std::env::var("GAP_PAGES_2_FULL")
        .map(|folder| std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap());
    let text = full.as_deref().unwrap_or(part);
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    eprintln!("{name}: {} cases", lines.len());
    lines
}

#[test]
fn the_rules_answer_as_typescript() {
    let mut seen = HashMap::<String, usize>::new();
    for case in lines(
        "pure",
        include_str!("../tests/fixtures/gap-pages-2-pure.jsonl"),
    ) {
        let kind = case[0].as_str().unwrap();
        let got = match kind {
            "ward" => json!(ward_of(case[1].as_str().unwrap())),
            "top" => {
                let groups: Groups = serde_json::from_value(case[1].clone()).unwrap();
                let max = usize::try_from(case[2].as_u64().unwrap()).unwrap();
                let wards = top_wards(&groups, max);
                json!(wards.iter().map(|w| [&w.en, &w.vi]).collect::<Vec<_>>())
            }
            "bands" => {
                let prices: Vec<(f64, i64)> = serde_json::from_value(case[1].clone()).unwrap();
                json!(live_rental_bands(&prices))
            }
            "page" => json!(page_number(case[1].as_str())),
            "last" => json!(last_page(case[1].as_i64().unwrap())),
            other => panic!("{other}"),
        };
        assert_eq!(got, *case.as_array().unwrap().last().unwrap(), "{case}");
        *seen.entry(kind.to_owned()).or_default() += 1;
    }
    assert!(seen["ward"] > 150 && seen["top"] > 40 && seen["bands"] > 600 && seen.len() == 5);
}

#[test]
fn a_grid_of_homes_has_at_least_the_floor() {
    let homes = |kinds: &[(Option<&str>, i64)], total| {
        let kinds = kinds.iter().map(|(k, n)| (k.map(str::to_owned), *n));
        homes_listed(true, kinds.collect(), total).map(|homes| homes.total)
    };
    let (house, office) = (Some("house-rental"), Some("office-rental"));
    // The cases of category-copy.d1.test.ts.
    assert_eq!(homes(&[(house, 2), (office, 9)], 90), None);
    assert_eq!(homes(&[(house, 1)], 1), Some(1));
    assert_eq!(homes(&[(Some("apartment-rental"), 10)], 400), Some(10));
    assert_eq!(homes(&[(office, 40), (None, 2)], 42), None);
    assert!(homes_listed(false, vec![(house.map(str::to_owned), 50)], 50).is_none());
}

/// A row of the feed. ⚠️ Unit `shared:app/api/listings#1` writes these traits for `CardRow` itself, with the SQL below.
#[derive(Clone)]
struct Card(CardRow);

impl Borrow<CardRow> for Card {
    fn borrow(&self) -> &CardRow {
        &self.0
    }
}

impl SeatRow for Card {
    fn id(&self) -> &str {
        &self.0.id
    }
    fn seller_id(&self) -> Option<&str> {
        Some(&self.0.seller_id)
    }
    fn price(&self) -> Option<f64> {
        Some(self.0.price)
    }
    fn title(&self) -> Option<&str> {
        Some(&self.0.title)
    }
}

impl Diversifiable for Card {
    fn id(&self) -> &str {
        &self.0.id
    }
    fn seller_id(&self) -> Option<&str> {
        Some(&self.0.seller_id)
    }
    fn subcategory_slug(&self) -> Option<&str> {
        self.0.subcategory_slug.as_deref()
    }
    fn listing_type(&self) -> Option<&str> {
        Some(&self.0.listing_type)
    }
    fn condition(&self) -> Option<&str> {
        self.0.condition.as_deref()
    }
    fn category_slug(&self) -> Option<&str> {
        Some(&self.0.category.slug)
    }
}

struct Pg {
    db: Db,
    edition: EditionScope,
}

const COLUMNS: [(&str, Column); 14] = [
    ("id", Column::Id),
    ("verified", Column::Verified),
    ("status", Column::Status),
    ("sellerId", Column::SellerId),
    ("categoryId", Column::CategoryId),
    ("subcategorySlug", Column::SubcategorySlug),
    ("location", Column::Location),
    ("district", Column::District),
    ("city", Column::City),
    ("buildingKey", Column::BuildingKey),
    ("affiliateUrl", Column::AffiliateUrl),
    ("updatedAt", Column::UpdatedAt),
    ("soldAt", Column::SoldAt),
    ("takenDownAt", Column::TakenDownAt),
];

fn write(sql: &mut QueryBuilder<Postgres>, where_: &ListingWhere) {
    let (parts, start, between) = match where_ {
        ListingWhere::And(parts) => (parts, "(true", " AND "),
        ListingWhere::Or(parts) => (parts, "(false", " OR "),
        ListingWhere::Not(part) => {
            sql.push("NOT ");
            return write(sql, part);
        }
        ListingWhere::CategorySlug(slugs) => {
            sql.push(r#""categoryId" IN (SELECT id FROM "Category" WHERE slug = ANY("#);
            sql.push_bind(slugs.clone()).push("))");
            return;
        }
        ListingWhere::Is(column, test) => {
            let name = COLUMNS.iter().find(|c| c.1 == *column).unwrap().0;
            sql.push(format!(r#""{name}""#));
            return write_test(sql, test);
        }
    };
    sql.push(start);
    for part in parts {
        sql.push(between);
        write(sql, part);
    }
    sql.push(")");
}

fn write_test(sql: &mut QueryBuilder<Postgres>, test: &Test) {
    let texts = |values: &[Scalar]| -> Vec<String> {
        let text = |v: &Scalar| match v {
            Scalar::Text(v) => v.clone(),
            other => panic!("{other:?}"),
        };
        values.iter().map(text).collect()
    };
    let (sign, value) = match test {
        Test::Null => {
            sql.push(" IS NULL");
            return;
        }
        Test::NotNull => {
            sql.push(" IS NOT NULL");
            return;
        }
        Test::In(v) => {
            sql.push(" = ANY(").push_bind(texts(v)).push(")");
            return;
        }
        Test::NotIn(v) => {
            sql.push(" <> ALL(").push_bind(texts(v)).push(")");
            return;
        }
        Test::Contains { text, .. } => {
            sql.push(" LIKE ").push_bind(format!("%{text}%"));
            return;
        }
        Test::StartsWith { text, .. } => {
            sql.push(" LIKE ").push_bind(format!("{text}%"));
            return;
        }
        Test::EndsWith { text, .. } => {
            sql.push(" LIKE ").push_bind(format!("%{text}"));
            return;
        }
        Test::Equals(v) => (" = ", v),
        Test::Differs(v) => (" <> ", v),
        Test::Above(v) => (" > ", v),
        other => panic!("{other:?}"),
    };
    sql.push(sign);
    match value {
        Scalar::Text(v) => sql.push_bind(v.clone()),
        Scalar::Flag(v) => sql.push_bind(*v),
        Scalar::Time(v) => sql.push_bind(*v),
        other => panic!("{other:?}"),
    };
}

impl PlaceSource for Pg {
    fn push_where(&self, sql: &mut QueryBuilder<Postgres>, where_: &ListingWhere) {
        write(sql, where_);
    }
}

impl Diversity<Card> for Pg {
    fn shared_seat_subcategories(&self) -> Vec<String> {
        SHARED_SEAT_SUBCATEGORIES.to_vec()
    }
    fn shared_seat_sellers(&self) -> Vec<Vec<String>> {
        SHARED_SEAT_SELLERS.values().cloned().collect()
    }
    fn goods_category_slugs(&self) -> Vec<String> {
        GOODS_CATEGORY_SLUGS.to_vec()
    }
    fn goods_seat_rows(&self) -> usize {
        GOODS_SEAT_ROWS
    }
    fn is_second_hand_goods(&self, row: &Card) -> bool {
        is_second_hand_goods(row)
    }
    fn merge_round_robin(&self, groups: Vec<Vec<Card>>) -> Vec<Card> {
        merge_round_robin(groups)
    }
    fn split_repeated_covers(&self, rows: Vec<Card>) -> (Vec<Card>, Vec<Card>) {
        split_repeated_covers(rows, |card| Some(&card.0.images))
    }
    fn diversify_by_seller(&self, rows: Vec<Card>, shared: bool, goods: bool) -> Vec<Card> {
        let seats = SeatOptions {
            shared_seats: shared,
            goods_seats: goods,
        };
        diversify_by_seller(rows, seats)
    }
}

impl FeedSource for Pg {
    type Row = Card;
    type Error = PlaceError;

    fn scope(
        &self,
        where_: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, PlaceError>> {
        async move {
            let scope = self.edition.scoped_listing(None, teachers).await?;
            Ok(scope.and_onto(where_))
        }
        .boxed()
    }

    fn rows(
        &self,
        where_: ListingWhere,
        order: Arc<[ListingOrder]>,
        skip: usize,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<Card>, PlaceError>> {
        async move {
            assert_eq!(order[..], ORDER);
            let mut sql = QueryBuilder::new(format!(
                r#"SELECT {CARD_COLUMNS} FROM {LISTING_FROM} WHERE l.id IN (SELECT id FROM "Listing" WHERE "#
            ));
            write(&mut sql, &where_);
            sql.push(r#") ORDER BY l."rankScore" DESC, l.id DESC OFFSET "#);
            sql.push_bind(i64::try_from(skip).unwrap()).push(" LIMIT ");
            sql.push_bind(i64::try_from(take).unwrap());
            let rows: Vec<CardRow> = sql.build_query_as().fetch_all(&self.db).await?;
            Ok(rows.into_iter().map(Card).collect())
        }
        .boxed()
    }

    fn seller_ranks(
        &self,
        where_: ListingWhere,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<SellerRank>, PlaceError>> {
        async move {
            let mut sql =
                QueryBuilder::new(r#"SELECT "sellerId", max("rankScore") FROM "Listing" WHERE "#);
            write(&mut sql, &where_);
            sql.push(r#" GROUP BY 1 ORDER BY 2 DESC, 1 DESC LIMIT "#);
            sql.push_bind(i64::try_from(take).unwrap());
            Ok(sql.build_query_as().fetch_all(&self.db).await?)
        }
        .boxed()
    }

    fn best_rank(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Option<f64>, PlaceError>> {
        async move {
            let mut sql = QueryBuilder::new(r#"SELECT max("rankScore") FROM "Listing" WHERE "#);
            write(&mut sql, &where_);
            Ok(sql.build().fetch_one(&self.db).await?.try_get(0)?)
        }
        .boxed()
    }
}

/// `GAP_PAGES_2_DB`: a database of `fleetdb`.
async fn seeded() -> (Db, PgConnection) {
    let url = std::env::var("GAP_PAGES_2_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let mut session = PgConnection::connect(&url).await.unwrap();
    let seed = include_str!("../tests/fixtures/gap-pages-2-seed.sql");
    sqlx::raw_sql(AssertSqlSafe(seed))
        .execute(&mut session)
        .await
        .unwrap();
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    (Db::connect(&config).await.unwrap(), session)
}

fn places(db: &Db, allowed: &str) -> Places<Pg> {
    let config = EditionConfig::from_env(|key| {
        let value = match key {
            "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
            "VISA_SHOP_OWNER_EMAIL" | "TRIP_DESK_OWNER_EMAIL" => "desk@example.test",
            "MARKETPLACE_ALLOWED_OWNER_EMAILS" => allowed,
            _ => return None,
        };
        Some(value.to_owned())
    });
    let edition = EditionScope::new(db.clone(), &config.unwrap());
    let source = Arc::new(Pg {
        db: db.clone(),
        edition: edition.clone(),
    });
    Places {
        db: db.clone(),
        districts: DistrictDirectory::new(db.clone(), edition.clone()),
        paid: PaidJobs::new(db.clone(), edition.clone()),
        feed: Arc::new(FeedWindow::new(Arc::clone(&source))),
        source,
        edition,
    }
}

fn sorted(value: Value) -> Value {
    match value {
        Value::Array(list) => list.into_iter().map(sorted).collect(),
        Value::Object(map) => {
            let mut fields: Vec<_> = map.into_iter().collect();
            fields.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(fields.into_iter().map(|(k, v)| (k, sorted(v))).collect())
        }
        other => other,
    }
}

/// 2026-12-25T18:30:00Z, the oracle's clock.
fn clock() -> DbTime {
    DbTime::from_millis(1_798_223_400_000).unwrap()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_page_answers_as_typescript() {
    let (db, mut session) = seeded().await;
    let open = include_str!("../tests/fixtures/gap-pages-2-place-open.jsonl");
    let allow = include_str!("../tests/fixtures/gap-pages-2-place-allow.jsonl");
    let mut outcomes = HashMap::<String, usize>::new();
    for (name, part, allowed) in [
        ("db-open", open, ""),
        ("db-allow", allow, "shop@example.test,other@example.test"),
    ] {
        let places = places(&db, allowed);
        for case in lines(name, part) {
            if case[0] != "place" {
                continue;
            }
            let asked: PlaceQuery = serde_json::from_value(case[1].clone()).unwrap();
            let answer = places.load(&asked, clock()).await.unwrap();
            // As it is sent: whole doubles without `.0`.
            let mut got: Value = serde_json::from_str(&stringify(&answer).unwrap()).unwrap();
            if let Some(listings) = got.get("listings").cloned() {
                let cards = listings.as_array().unwrap();
                let ids = cards.iter().map(|card| card["id"].clone()).collect();
                let named = cards.iter().filter(|card| card.get("titleI18n").is_some());
                let i18n = json!(named.count());
                let text = stringify(&sorted(listings.clone())).unwrap();
                let hash: String = Sha256::digest(&text)
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                if let (true, Some(cards)) = (json!(hash) != case[2]["cards"], case.get(3)) {
                    assert_eq!(sorted(listings), *cards, "{}", case[1]);
                }
                got["listings"] = ids;
                got["i18n"] = i18n;
                got["cards"] = json!(hash);
            }
            assert_eq!(got, case[2], "{name} {}", case[1]);
            let outcome = got["outcome"].as_str().unwrap().to_owned();
            *outcomes.entry(outcome).or_default() += 1;
        }
    }
    eprintln!("{outcomes:?}");
    assert!(outcomes.len() == 4 && outcomes.values().all(|n| *n > 20));

    // A saved teacher shows at once, another listing with the window's memo.
    let places = places(&db, "");
    let count = async |category: &str| {
        let asked = json!({ "category": category, "place": "d7" });
        let asked = serde_json::from_value(asked).unwrap();
        match places.load(&asked, clock()).await.unwrap() {
            PlaceAnswer::Found(view) => view.listings.first().unwrap().id.clone(),
            other => panic!("{other:?}"),
        }
    };
    let before = [count("teachers").await, count("rentals").await];
    let up = r#"UPDATE "Listing" SET "rankScore" = 1000 WHERE id IN (
        SELECT min(id) FROM "Listing" WHERE district = 'Quận 7' AND "sellerId" = 'other' AND verified
          AND ("categoryId" = 't' OR "subcategorySlug" = 'room-rental') GROUP BY "categoryId")"#;
    sqlx::raw_sql(up).execute(&mut session).await.unwrap();
    assert_ne!(count("teachers").await, before[0]);
    assert_eq!(count("rentals").await, before[1]);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_failed_read_is_an_error() {
    let (db, _session) = seeded().await;
    // No such desk: the scope refuses, and no page may say "not found" for it.
    let mut places = places(&db, "");
    let config = EditionConfig::from_env(|key| {
        let value = match key {
            "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
            "VISA_SHOP_OWNER_EMAIL" | "TRIP_DESK_OWNER_EMAIL" => "nobody@example.test",
            _ => return None,
        };
        Some(value.to_owned())
    });
    places.edition = EditionScope::new(db, &config.unwrap());
    let asked = json!({ "category": "rentals", "place": "d7" });
    let asked = serde_json::from_value(asked).unwrap();
    let error = places.load(&asked, clock()).await.unwrap_err();
    assert!(matches!(error, PlaceError::Scope(_)), "{error}");
}
