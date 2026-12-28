//! The home and category pages against what the TypeScript pages drew over the same rows (`w/gap-pages-1/oracle/run-pages.sh`).
//! The feed's source belongs to the unit of `/api/listings`; the one here turns only the filters these two pages build into SQL.

// A filter or an outcome no page of this file has is a failure of the test.
#![allow(clippy::panic)]

use super::*;
use eno_base::edition::{Edition, EditionConfig};
use eno_db::sqlx::{Postgres, QueryBuilder};
use eno_listings::feed_diversity::{
    self, Diversifiable, GOODS_CATEGORY_SLUGS, GOODS_SEAT_ROWS, SHARED_SEAT_SELLERS,
    SHARED_SEAT_SUBCATEGORIES, SeatOptions,
};
use eno_listings::feed_window::{Diversity, SeatRow, SellerRank};
use eno_listings::serialize::{CARD_COLUMNS, LISTING_FROM};
use serde_json::json;

const SEED: &str = include_str!("../tests/fixtures/gap-pages-1-feed.sql");
const EXPECTED: &str = include_str!("../tests/fixtures/gap-pages-1-feed.json");

type Outcome = Result<(), Box<dyn std::error::Error>>;

#[derive(Clone)]
struct Row(CardRow);

impl Borrow<CardRow> for Row {
    fn borrow(&self) -> &CardRow {
        &self.0
    }
}

impl SeatRow for Row {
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

impl Diversifiable for Row {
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

fn column(c: Column) -> &'static str {
    match c {
        Column::Id => r#"l."id""#,
        Column::Verified => r#"l."verified""#,
        Column::Status => r#"l."status""#,
        Column::SellerId => r#"l."sellerId""#,
        Column::CategoryId => r#"l."categoryId""#,
        Column::SubcategorySlug => r#"l."subcategorySlug""#,
        Column::AffiliateUrl => r#"l."affiliateUrl""#,
        Column::UpdatedAt => r#"l."updatedAt""#,
        Column::SoldAt => r#"l."soldAt""#,
        Column::TakenDownAt => r#"l."takenDownAt""#,
        other => panic!("no page of this file filters on {other:?}"),
    }
}

fn bind(q: &mut QueryBuilder<Postgres>, value: &Scalar) {
    match value {
        Scalar::Text(v) => q.push_bind(v.clone()),
        Scalar::Flag(v) => q.push_bind(*v),
        Scalar::Time(v) => q.push_bind(*v),
        other => panic!("unused value {other:?}"),
    };
}

fn compile(q: &mut QueryBuilder<Postgres>, w: &ListingWhere) {
    match w {
        ListingWhere::And(all) | ListingWhere::Or(all) => {
            let (glue, empty) = if matches!(w, ListingWhere::And(_)) {
                (" AND ", "TRUE")
            } else {
                (" OR ", "FALSE")
            };
            q.push("(");
            if all.is_empty() {
                q.push(empty);
            }
            for (i, part) in all.iter().enumerate() {
                if i > 0 {
                    q.push(glue);
                }
                compile(q, part);
            }
            q.push(")");
        }
        ListingWhere::Is(c, test) => {
            q.push(column(*c));
            match test {
                Test::Null => {
                    q.push(" IS NULL");
                }
                Test::Equals(v) => {
                    q.push(" = ");
                    bind(q, v);
                }
                Test::Differs(v) => {
                    q.push(" <> ");
                    bind(q, v);
                }
                Test::Above(v) => {
                    q.push(" > ");
                    bind(q, v);
                }
                Test::In(v) | Test::NotIn(v) => {
                    let texts: Vec<String> = v
                        .iter()
                        .filter_map(|s| match s {
                            Scalar::Text(t) => Some(t.clone()),
                            _ => None,
                        })
                        .collect();
                    q.push(if matches!(test, Test::In(_)) {
                        " = ANY("
                    } else {
                        " <> ALL("
                    });
                    q.push_bind(texts);
                    q.push(")");
                }
                other => panic!("unused test {other:?}"),
            }
        }
        other => panic!("unused filter {other:?}"),
    }
}

struct Source {
    db: Db,
    scope: EditionScope,
}

impl Source {
    async fn scoped(&self, w: ListingWhere, teachers: bool) -> Result<ListingWhere, String> {
        let scope = self
            .scope
            .scoped_listing(None, teachers)
            .await
            .map_err(|e| format!("{e:?}"))?;
        let mut parts = vec![w];
        if let Some(seller) = scope.seller {
            if let Some(ids) = seller.r#in {
                let ids = ids.into_iter().map(Scalar::Text).collect();
                parts.push(ListingWhere::Is(Column::SellerId, Test::In(ids)));
            }
            if let Some(ids) = seller.not_in {
                let ids = ids.into_iter().map(Scalar::Text).collect();
                parts.push(ListingWhere::Is(Column::SellerId, Test::NotIn(ids)));
            }
        }
        if let Some(category) = scope.category_not {
            parts.push(ListingWhere::Is(
                Column::CategoryId,
                Test::Differs(Scalar::Text(category)),
            ));
        }
        Ok(ListingWhere::And(parts))
    }
}

impl Diversity<Row> for Source {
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
    fn is_second_hand_goods(&self, row: &Row) -> bool {
        feed_diversity::is_second_hand_goods(row)
    }
    fn merge_round_robin(&self, groups: Vec<Vec<Row>>) -> Vec<Row> {
        feed_diversity::merge_round_robin(groups)
    }
    fn split_repeated_covers(&self, rows: Vec<Row>) -> (Vec<Row>, Vec<Row>) {
        feed_diversity::split_repeated_covers(rows, |r| Some(r.0.images.as_str()))
    }
    fn diversify_by_seller(&self, rows: Vec<Row>, shared: bool, goods: bool) -> Vec<Row> {
        let opts = SeatOptions {
            shared_seats: shared,
            goods_seats: goods,
        };
        feed_diversity::diversify_by_seller(rows, opts)
    }
}

impl FeedSource for Source {
    type Row = Row;
    type Error = String;

    fn scope(&self, w: ListingWhere, t: bool) -> BoxFuture<'_, Result<ListingWhere, String>> {
        Box::pin(self.scoped(w, t))
    }

    fn rows(
        &self,
        w: ListingWhere,
        order: Arc<[ListingOrder]>,
        skip: usize,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<Row>, String>> {
        Box::pin(async move {
            assert_eq!(&*order, FEED_ORDER.as_slice());
            let mut q = QueryBuilder::<Postgres>::new(format!(
                "SELECT {CARD_COLUMNS} FROM {LISTING_FROM} WHERE "
            ));
            compile(&mut q, &w);
            q.push(r#" ORDER BY l."rankScore" DESC, l."id" DESC OFFSET "#);
            q.push_bind(skip as i64);
            q.push(" LIMIT ");
            q.push_bind(take as i64);
            let rows: Vec<CardRow> = q
                .build_query_as()
                .fetch_all(&self.db)
                .await
                .map_err(|e| e.to_string())?;
            Ok(rows.into_iter().map(Row).collect())
        })
    }

    fn seller_ranks(
        &self,
        w: ListingWhere,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<SellerRank>, String>> {
        Box::pin(async move {
            let mut q = QueryBuilder::<Postgres>::new(
                r#"SELECT l."sellerId", max(l."rankScore") FROM "Listing" l WHERE "#,
            );
            compile(&mut q, &w);
            q.push(" GROUP BY 1 ORDER BY 2 DESC, 1 DESC LIMIT ");
            q.push_bind(take as i64);
            let ranks = q.build_query_as().fetch_all(&self.db).await;
            ranks.map_err(|e| e.to_string())
        })
    }

    fn best_rank(&self, w: ListingWhere) -> BoxFuture<'_, Result<Option<f64>, String>> {
        Box::pin(async move {
            let mut q = QueryBuilder::<Postgres>::new(
                r#"SELECT max(l."rankScore") FROM "Listing" l WHERE "#,
            );
            compile(&mut q, &w);
            let best = q.build_query_scalar().fetch_one(&self.db).await;
            best.map_err(|e| e.to_string())
        })
    }
}

impl Departures for Source {
    type Error = String;

    fn scope(&self, w: ListingWhere, t: bool) -> BoxFuture<'_, Result<ListingWhere, String>> {
        Box::pin(self.scoped(w, t))
    }

    fn count(&self, w: ListingWhere, take: i64) -> BoxFuture<'_, Result<i64, String>> {
        Box::pin(async move {
            let mut q = QueryBuilder::<Postgres>::new(
                r#"SELECT count(*) FROM (SELECT 1 FROM "Listing" l WHERE "#,
            );
            compile(&mut q, &w);
            q.push(" LIMIT ");
            q.push_bind(take);
            q.push(") few");
            let n = q.build_query_scalar().fetch_one(&self.db).await;
            n.map_err(|e| e.to_string())
        })
    }
}

/// The reads of other units: the trending one hands back what it was told to leave out, the other two fail.
struct Reads {
    fails: bool,
}

impl HomeReads for Reads {
    type Category = String;
    type Business = String;
    type Rail = String;

    fn categories(&self) -> BoxFuture<'_, Result<Vec<String>, Error>> {
        let fails = self.fails;
        Box::pin(async move {
            if fails {
                Err(Error::Db(DbError::from(sqlx::Error::PoolTimedOut)))
            } else {
                Ok(vec!["c".to_owned()])
            }
        })
    }
    fn businesses(&self) -> BoxFuture<'_, Result<Vec<String>, Error>> {
        Box::pin(async { Err(Error::Db(DbError::from(sqlx::Error::PoolTimedOut))) })
    }
    fn trending(&self, exclude: Vec<String>) -> BoxFuture<'_, Result<Vec<Value>, Error>> {
        Box::pin(async move {
            // Vietnamese titles, so that no translation is asked for.
            Ok(exclude
                .iter()
                .chain(&exclude)
                .map(|id| json!({ "id": id, "title": "x", "titleVi": "x" }))
                .collect())
        })
    }
    fn rails<'a>(
        &'a self,
        exclude: Vec<String>,
        title_lang: Option<&'a str>,
        per_rail: usize,
    ) -> BoxFuture<'a, Result<Vec<String>, Error>> {
        Box::pin(async move {
            Ok(vec![format!(
                "{} {title_lang:?} {per_rail}",
                exclude.join(",")
            )])
        })
    }
}

fn ids(cards: &[Value]) -> Value {
    cards.iter().map(|c| c["id"].clone()).collect()
}

fn js<T: Serialize + ?Sized>(value: &T) -> Result<Value, serde_json::Error> {
    js_compat::json::parse(&js_compat::json::stringify(value)?)
}

#[test]
fn page_numbers() {
    for (total, last) in [(-1, 1), (0, 1), (24, 1), (25, 2), (4800, 200), (4801, 200)] {
        assert_eq!(last_page_of(total), last, "{total}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn home_and_category_pages_match_the_type_script() -> Outcome {
    let _alone = DATABASE.lock().await;
    let url = std::env::var("ENO_FLEET_DB")?;
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::connect(&eno_db::DbConfig::new(&url)?.role_check(eno_db::RoleCheck::Off)).await?;
    db.transaction(|tx| {
        Box::pin(async move {
            sqlx::raw_sql(SEED).execute(&mut **tx).await?;
            Ok::<_, DbError>(())
        })
    })
    .await?;
    let want = js_compat::json::parse(EXPECTED)?;
    let scope = EditionScope::new(
        db.clone(),
        &EditionConfig {
            edition: Edition::Marketplace,
            hidden_desk_emails: vec!["hidden@example.com".to_owned()],
            allowed_emails: Vec::new(),
            visa_emails: Vec::new(),
            trip_emails: Vec::new(),
        },
    );
    let source = Arc::new(Source {
        db: db.clone(),
        scope: scope.clone(),
    });
    let feed = FeedWindow::new(Arc::clone(&source));
    let paid = PaidJobs::new(db.clone(), scope.clone());
    let models = ModelPages::new(db.clone(), scope.clone());
    let now = DbTime::now();

    let reads = Reads { fails: false };
    let home = page_home(&db, &scope, &feed, &reads, None, now)
        .await
        .map_err(|e| format!("{e:?}"))?;
    assert_eq!(ids(&home.listings), want["home"]["listings"]);
    assert_eq!(json!(home.total), want["home"]["total"]);
    let teachers: Vec<&str> = home.teachers.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(json!(teachers), want["home"]["teachers"]);
    let (mut got, mut first) = (js(&home.listings[0])?, want["home"]["first"].clone());
    // Seeded as "now less some days", so the two runs differ.
    for card in [&mut got, &mut first] {
        card.as_object_mut().ok_or("card")?.remove("postedAt");
    }
    assert_eq!(got, first);
    // Trending and the rails are told to leave the first page out; trending is cut to twelve.
    let shown: Vec<&str> = home
        .listings
        .iter()
        .filter_map(|c| c["id"].as_str())
        .collect();
    assert_eq!(ids(&home.trending), json!(shown));
    assert_eq!(
        home.category_rails,
        [format!("{} None 16", shown.join(","))]
    );
    assert!(home.businesses.is_empty());
    assert!(
        page_home(&db, &scope, &feed, &Reads { fails: true }, None, now)
            .await
            .is_err()
    );

    let category = async |slug: &str, page: u32| {
        let q = CategoryPageQuery {
            page,
            title_lang: None,
            price_links: true,
        };
        page_category(
            &db,
            &scope,
            &feed,
            source.as_ref(),
            source.as_ref(),
            &paid,
            &models,
            slug,
            q,
            now,
        )
        .await
        .map_err(|e| format!("{slug} {page}: {e:?}"))
    };
    let loaded = want["loaded"].as_array().ok_or("loaded")?;
    for case in want["categories"].as_array().ok_or("categories")? {
        let slug = case["category"].as_str().ok_or("slug")?;
        let number: u32 = case["page"].as_str().map_or(Ok(1), str::parse)?;
        let at = format!("{slug} {number}");
        let outcome = category(slug, number).await?;
        if case["error"] == "not_found" {
            match outcome {
                CategoryOutcome::NotFound => assert_eq!(slug, "nothing"),
                CategoryOutcome::PastLast { .. } => assert_ne!(slug, "nothing"),
                CategoryOutcome::Page(_) => panic!("{at} is a page"),
            }
            continue;
        }
        let CategoryOutcome::Page(page) = outcome else {
            panic!("{at} is no page")
        };
        assert_eq!(ids(&page.listings), case["listings"], "{at}");
        if !case["gridTotal"].is_null() {
            assert_eq!(json!(page.grid_total), case["gridTotal"], "{at}");
        }
        assert_eq!(js(&page.price_pages)?, case["pricePages"], "{at}");
        assert_eq!(js(&page.job_cities)?, case["jobCities"], "{at}");
        let jobs = if slug == "jobs" {
            want["paid"].clone()
        } else {
            json!(0)
        };
        assert_eq!(json!(page.paid_jobs), jobs, "{at}");

        let Some(all) = loaded.iter().find(|l| l["slug"] == slug) else {
            continue;
        };
        assert_eq!(json!(page.live), all["live"], "{at}");
        assert_eq!(js(&page.rentals)?, all["rentals"], "{at}");
        assert_eq!(json!(page.linked_count), all["linkedCount"], "{at}");
        assert_eq!(js(&page.top_subcategories)?, all["top"], "{at}");
        assert_eq!(js(&page.district_chips)?, all["districtChips"], "{at}");
        assert_eq!(js(&page.city_chips)?, all["cityChips"], "{at}");
        assert_eq!(json!(page.teaching_jobs), all["teachingJobs"], "{at}");
        assert_eq!(js(&page.more_teachers)?, all["moreTeachers"], "{at}");
        assert_eq!(json!(page.empty_for_window), all["empty"], "{at}");
        let counts = if is_goods_category(Some(slug)) {
            all["subcatCounts"].clone()
        } else {
            json!({})
        };
        assert_eq!(Value::Object(page.subcat_counts.clone()), counts, "{at}");
        let others: Vec<&str> = page
            .other_categories
            .iter()
            .map(|c| c.slug.as_str())
            .collect();
        assert_eq!(json!(others), all["others"], "{at}");
    }
    for (slug, page) in [("electronics", 0), ("electronics", 201), ("a\0", 1)] {
        assert!(
            matches!(category(slug, page).await?, CategoryOutcome::NotFound),
            "{slug} {page}"
        );
    }
    Ok(())
}
