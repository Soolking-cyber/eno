//! Against `tests/fixtures/feed-window-*.jsonl` and `feed-pages.jsonl`: `feed-window.ts` over an in-memory `db.listing`,
//! recorded by `w/shared-lib-18/oracle/window.ts`. The source here keeps the same rows and reads a [`ListingWhere`].

#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;
use crate::feed_diversity::{self as rules, Diversifiable, SeatOptions};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Clone, Debug, Default)]
struct Row {
    id: String,
    seller: Option<String>,
    sub: Option<String>,
    rank: f64,
    price: Option<f64>,
    title: String,
    /// The JSON text of the column.
    images: String,
    listing_type: String,
    condition: String,
    category: String,
}

impl SeatRow for Row {
    fn id(&self) -> &str {
        &self.id
    }
    fn seller_id(&self) -> Option<&str> {
        self.seller.as_deref()
    }
    fn price(&self) -> Option<f64> {
        self.price
    }
    fn title(&self) -> Option<&str> {
        Some(&self.title)
    }
}

impl Diversifiable for Row {
    fn id(&self) -> &str {
        &self.id
    }
    fn seller_id(&self) -> Option<&str> {
        self.seller.as_deref()
    }
    fn subcategory_slug(&self) -> Option<&str> {
        self.sub.as_deref()
    }
    fn listing_type(&self) -> Option<&str> {
        Some(&self.listing_type)
    }
    fn condition(&self) -> Option<&str> {
        Some(&self.condition)
    }
    fn category_slug(&self) -> Option<&str> {
        Some(&self.category)
    }
}

#[derive(Default)]
struct Fake {
    rows: Mutex<Vec<Row>>,
    log: Mutex<Vec<String>>,
    fail: Mutex<Vec<usize>>,
    /// The next split of covers panics.
    panics: AtomicBool,
    fatal: bool,
    running: AtomicUsize,
    most: AtomicUsize,
}

fn matches(row: &Row, w: &ListingWhere) -> bool {
    match w {
        ListingWhere::And(all) => all.iter().all(|w| matches(row, w)),
        ListingWhere::Or(any) => any.iter().any(|w| matches(row, w)),
        ListingWhere::CategorySlug(slugs) => slugs.contains(&row.category),
        ListingWhere::Not(_) => panic!("the window writes no NOT"),
        ListingWhere::Is(column, test) => {
            let value = match column {
                Column::Id => Some(row.id.as_str()),
                Column::SellerId => row.seller.as_deref(),
                Column::SubcategorySlug => row.sub.as_deref(),
                Column::Title => Some(row.title.as_str()),
                Column::ListingType => Some(row.listing_type.as_str()),
                Column::Condition => Some(row.condition.as_str()),
                other => panic!("{other:?}"),
            };
            let among =
                |list: &[Scalar]| value.is_some_and(|v| list.contains(&Scalar::Text(v.to_owned())));
            match test {
                Test::Null => value.is_none(),
                Test::Equals(s) => among(std::slice::from_ref(s)),
                Test::In(list) => among(list),
                Test::NotIn(list) => list.is_empty() || (value.is_some() && !among(list)),
                other => panic!("{other:?}"),
            }
        }
    }
}

impl Fake {
    /// Counts the query, and fails it if asked to.
    async fn step<T>(&self, line: String, answer: T) -> Result<T, String> {
        let n = {
            let mut log = self.log.lock().unwrap();
            log.push(line);
            log.len() - 1
        };
        let running = self.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(running, Ordering::SeqCst);
        tokio::task::yield_now().await;
        self.running.fetch_sub(1, Ordering::SeqCst);
        if self.fail.lock().unwrap().contains(&n) {
            Err("injected".to_owned())
        } else {
            Ok(answer)
        }
    }

    fn found(&self, w: &ListingWhere) -> Vec<Row> {
        let rows = self.rows.lock().unwrap();
        rows.iter().filter(|r| matches(r, w)).cloned().collect()
    }

    fn queries(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
}

impl Diversity<Row> for Fake {
    fn shared_seat_subcategories(&self) -> Vec<String> {
        rules::SHARED_SEAT_SUBCATEGORIES.to_vec()
    }
    fn shared_seat_sellers(&self) -> Vec<Vec<String>> {
        rules::SHARED_SEAT_SELLERS.values().cloned().collect()
    }
    fn goods_category_slugs(&self) -> Vec<String> {
        rules::GOODS_CATEGORY_SLUGS.to_vec()
    }
    fn goods_seat_rows(&self) -> usize {
        rules::GOODS_SEAT_ROWS
    }
    fn is_second_hand_goods(&self, row: &Row) -> bool {
        rules::is_second_hand_goods(row)
    }
    fn merge_round_robin(&self, groups: Vec<Vec<Row>>) -> Vec<Row> {
        rules::merge_round_robin(groups)
    }
    fn split_repeated_covers(&self, rows: Vec<Row>) -> (Vec<Row>, Vec<Row>) {
        assert!(!self.panics.swap(false, Ordering::SeqCst), "injected");
        rules::split_repeated_covers(rows, |r| Some(&r.images))
    }
    fn diversify_by_seller(
        &self,
        rows: Vec<Row>,
        shared_seats: bool,
        goods_seats: bool,
    ) -> Vec<Row> {
        rules::diversify_by_seller(
            rows,
            SeatOptions {
                shared_seats,
                goods_seats,
            },
        )
    }
}

impl FeedSource for Fake {
    type Row = Row;
    type Error = String;

    fn scope(
        &self,
        w: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, String>> {
        let hidden: &[&str] = if teachers {
            &["hidden"]
        } else {
            &["hidden", "teacher"]
        };
        let out = is(Column::SellerId, Test::NotIn(texts(hidden.iter().copied())));
        Box::pin(async move { Ok(and(vec![w, out])) })
    }

    fn rows(
        &self,
        w: ListingWhere,
        order: Arc<[ListingOrder]>,
        skip: usize,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<Row>, String>> {
        let mut found = self.found(&w);
        found.sort_by(|a, b| {
            let each = order.iter().map(|o| {
                let by = match o.column {
                    OrderColumn::RankScore => a.rank.total_cmp(&b.rank),
                    // Nulls last, as ascending order puts them.
                    OrderColumn::Price => a
                        .price
                        .unwrap_or(f64::INFINITY)
                        .total_cmp(&b.price.unwrap_or(f64::INFINITY)),
                    OrderColumn::Id => a.id.cmp(&b.id),
                    other => panic!("{other:?}"),
                };
                if o.descending { by.reverse() } else { by }
            });
            each.fold(std::cmp::Ordering::Equal, std::cmp::Ordering::then)
        });
        let found: Vec<Row> = found.into_iter().skip(skip).take(take).collect();
        let line = format!("rows {skip} {take} {}", found.len());
        Box::pin(self.step(line, found))
    }

    fn seller_ranks(
        &self,
        w: ListingWhere,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<(String, Option<f64>)>, String>> {
        let mut max: HashMap<String, f64> = HashMap::new();
        for row in self.found(&w) {
            let best = max.entry(row.seller.unwrap()).or_insert(f64::NEG_INFINITY);
            *best = best.max(row.rank);
        }
        let mut out: Vec<(String, f64)> = max.into_iter().collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
        out.truncate(take);
        let line = format!("group {take} {}", out.len());
        let out = out.into_iter().map(|(s, m)| (s, Some(m))).collect();
        Box::pin(self.step(line, out))
    }

    fn best_rank(&self, w: ListingWhere) -> BoxFuture<'_, Result<Option<f64>, String>> {
        let best = self.found(&w).iter().map(|r| r.rank).reduce(f64::max);
        Box::pin(self.step("max".to_owned(), best))
    }

    fn is_fatal(&self, _: &String) -> bool {
        self.fatal
    }
}

const RANKED: [ListingOrder; 2] = [
    ListingOrder {
        column: OrderColumn::RankScore,
        descending: true,
    },
    ListingOrder {
        column: OrderColumn::Id,
        descending: true,
    },
];
const CHEAPEST: [ListingOrder; 2] = [
    ListingOrder {
        column: OrderColumn::Price,
        descending: false,
    },
    ListingOrder {
        column: OrderColumn::Id,
        descending: true,
    },
];

fn lines(text: &str) -> impl Iterator<Item = Value> {
    text.lines().map(|l| serde_json::from_str(l).unwrap())
}

/// The rows of every dataset.
fn data() -> Vec<Vec<Row>> {
    let text = concat!(
        include_str!("../../tests/fixtures/feed-window-data-1.jsonl"),
        include_str!("../../tests/fixtures/feed-window-data-2.jsonl"),
    );
    // The first line: the constants of the seat rules.
    let all = lines(text).skip(1);
    let word = |v: &Value| v.as_str().unwrap().to_owned();
    let maybe = |v: &Value| v.as_str().map(str::to_owned);
    let datasets = all.map(|set| {
        let rows = set["rows"].as_array().unwrap().iter();
        rows.map(|r| Row {
            id: word(&r[0]),
            seller: maybe(&r[1]),
            sub: maybe(&r[2]),
            rank: r[3].as_f64().unwrap(),
            price: r[4].as_f64(),
            title: word(&r[5]),
            images: maybe(&r[6]).map_or_else(
                || "[]".to_owned(),
                |hash| format!(r#"["https://x.test/a-h{hash}.jpg"]"#),
            ),
            listing_type: word(&r[7]),
            condition: word(&r[8]),
            category: word(&r[9]),
        })
        .collect()
    });
    datasets.collect()
}

fn fake(rows: &[Row]) -> Arc<Fake> {
    Arc::new(Fake {
        rows: Mutex::new(rows.to_vec()),
        ..Fake::default()
    })
}

fn ids(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(SeatRow::id).collect()
}

fn all_of() -> ListingWhere {
    and(Vec::new())
}

fn seats(shared_seats: bool, goods_seats: bool) -> FeedOpts {
    FeedOpts {
        shared_seats,
        goods_seats,
        ..FeedOpts::default()
    }
}

#[tokio::test]
async fn every_window_is_the_typescripts() {
    let datasets = data();
    let runs = concat!(
        include_str!("../../tests/fixtures/feed-window-runs-1.jsonl"),
        include_str!("../../tests/fixtures/feed-window-runs-2.jsonl"),
        include_str!("../../tests/fixtures/feed-window-runs-3.jsonl"),
    );
    let mut n = 0;
    for case in lines(runs) {
        let d = usize::try_from(case["d"].as_u64().unwrap()).unwrap();
        let source = fake(&datasets[d]);
        *source.fail.lock().unwrap() = serde_json::from_value(case["fail"].clone()).unwrap();
        let window = FeedWindow::new(Arc::clone(&source));
        let order = if case["price"] == true {
            &CHEAPEST
        } else {
            &RANKED
        };
        let opts = FeedOpts {
            shared_seats: case["shared"] == true,
            goods_seats: case["goods"] == true,
            teachers: case["teachers"] == true,
            fresh: false,
        };
        let got = window.window(all_of(), order, opts).await;
        let got = got.ok().map(|rows| json!(ids(&rows)));
        let tag = format!(
            "d={d} shared={} goods={} price={} fail={}",
            opts.shared_seats, opts.goods_seats, case["price"], case["fail"]
        );
        assert_eq!(got.unwrap_or_default(), case["ids"], "{tag}");
        assert_eq!(json!(source.queries()), case["queries"], "{tag}");
        // Whether it was remembered.
        source.fail.lock().unwrap().clear();
        window.window(all_of(), order, opts).await.unwrap();
        assert_eq!(!source.queries().is_empty(), case["again"] == true, "{tag}");
        assert!(source.most.load(Ordering::SeqCst) <= FAN_OUT);
        n += 1;
    }
    assert!(n > 150, "{n}");
}

#[tokio::test]
async fn pages_seats_and_plans_are_the_typescripts() {
    let datasets = data();
    let mut n = 0;
    for case in lines(include_str!("../../tests/fixtures/feed-pages.jsonl")) {
        if let Some(rows) = case["seat"].as_array() {
            let rows: Vec<Row> = rows
                .iter()
                .map(|r| Row {
                    id: r["id"].as_str().unwrap().to_owned(),
                    seller: r["sellerId"].as_str().map(str::to_owned),
                    price: r["price"].as_f64(),
                    ..Row::default()
                })
                .collect();
            let source = Fake::default();
            let free_first = case["freeFirst"] == true;
            let dealt = seat_order(rows, free_first, |g| source.merge_round_robin(g));
            assert_eq!(json!(ids(&dealt)), case["ids"], "{case}");
        } else if let Some(plan) = case["plan"].as_array() {
            let at = |i: usize| usize::try_from(plan[i].as_u64().unwrap()).unwrap();
            let ours = feed_page_plan(at(0), at(1), at(2));
            let from = ours
                .from_head
                .map(|(start, end)| json!({ "start": start, "end": end }));
            let ours =
                json!({ "fromHead": from, "tailSkip": ours.tail_skip, "tailTake": ours.tail_take });
            assert_eq!(ours, case["out"], "{case}");
        } else {
            let d = usize::try_from(case["page"].as_u64().unwrap()).unwrap();
            let source = fake(&datasets[d]);
            let window = FeedWindow::new(Arc::clone(&source));
            let head = window.window(all_of(), &RANKED, seats(false, false)).await;
            let head = head.unwrap();
            source.queries();
            let number = |name: &str| usize::try_from(case[name].as_u64().unwrap()).unwrap();
            let page = feed_page_after_head(
                &*source,
                &head,
                all_of(),
                &RANKED,
                number("offset"),
                number("limit"),
                false,
            );
            assert_eq!(json!(ids(&page.await.unwrap())), case["ids"], "{case}");
            assert_eq!(json!(source.queries()), case["queries"], "{case}");
        }
        n += 1;
    }
    assert!(n > 100, "{n}");
}

#[tokio::test]
async fn the_memo_is_shared_timed_bounded_and_skipped_when_fresh() {
    let datasets = data();
    let source = fake(&datasets[3]);
    let window = FeedWindow::new(Arc::clone(&source));
    let plain = seats(false, false);
    let ask = |w: ListingWhere, o: FeedOpts| window.window(w, &RANKED, o);

    // Two callers at once build once.
    let (a, b) = tokio::join!(ask(all_of(), plain), ask(all_of(), plain));
    let built = source.queries().len();
    assert_eq!(ids(&a.unwrap()), ids(&b.unwrap()));
    ask(all_of(), plain).await.unwrap();
    assert!(source.queries().is_empty());

    // Fresh neither reads nor writes.
    let fresh = FeedOpts {
        fresh: true,
        ..plain
    };
    ask(all_of(), fresh).await.unwrap();
    assert_eq!(source.queries().len(), built);
    assert_eq!(window.memo.lock().unwrap().len(), 1);

    // Other seat rules are another window.
    ask(all_of(), seats(true, false)).await.unwrap();
    assert!(!source.queries().is_empty());

    // After a minute it is built again.
    for entry in window.memo.lock().unwrap().values_mut() {
        entry.at -= WINDOW_TTL;
    }
    ask(all_of(), plain).await.unwrap();
    assert_eq!(source.queries().len(), built);

    // Thirty-two is the most: the oldest goes, and a hit counts as a use.
    let other = |i: usize| and(vec![and(Vec::new()); i + 1]);
    ask(all_of(), seats(true, false)).await.unwrap();
    for i in 0..WINDOW_CACHE_MAX - 2 {
        ask(other(i), plain).await.unwrap();
    }
    assert_eq!(window.memo.lock().unwrap().len(), WINDOW_CACHE_MAX);
    source.queries();
    // The oldest, used again.
    ask(all_of(), plain).await.unwrap();
    assert!(source.queries().is_empty());
    ask(other(100), plain).await.unwrap();
    source.queries();
    ask(all_of(), plain).await.unwrap();
    assert!(source.queries().is_empty());
    ask(all_of(), seats(true, false)).await.unwrap();
    assert!(!source.queries().is_empty());
    assert_eq!(window.memo.lock().unwrap().len(), WINDOW_CACHE_MAX);

    // What is older than its minute goes with the next new one.
    for entry in window.memo.lock().unwrap().values_mut() {
        entry.at -= WINDOW_TTL;
    }
    ask(other(101), plain).await.unwrap();
    assert_eq!(window.memo.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn every_head_is_the_typescripts() {
    let datasets = data();
    let mut n = 0;
    for case in lines(include_str!("../../tests/fixtures/feed-window-heads.jsonl")) {
        let d = usize::try_from(case["d"].as_u64().unwrap()).unwrap();
        let window = FeedWindow::new(fake(&datasets[d]));
        let o = seats(case["shared"] == true, case["goods"] == true);
        let head = window.head(all_of(), &RANKED, o).await.unwrap();
        assert_eq!(json!(ids(&head)), case["ids"], "{d} {o:?}");
        n += 1;
    }
    assert!(n > 50, "{n}");
}

#[tokio::test]
async fn no_place_in_the_pool_is_an_error_not_a_lesser_window() {
    let datasets = data();
    // The grouping, one of the fan-out: both would else be served as the plain top sixty.
    for failing in [0, 2] {
        let source = Arc::new(Fake {
            rows: Mutex::new(datasets[3].clone()),
            fail: Mutex::new(vec![failing]),
            fatal: true,
            ..Fake::default()
        });
        let window = FeedWindow::new(source);
        let got = window.window(all_of(), &RANKED, seats(false, false)).await;
        assert_eq!(got.unwrap_err().to_string(), "injected");
        assert!(window.memo.lock().unwrap().is_empty());
    }
}

/// As in the TypeScript, where any throw while building drops the entry.
#[tokio::test]
async fn a_build_that_panics_is_not_remembered() {
    let datasets = data();
    let source = fake(&datasets[3]);
    source.panics.store(true, Ordering::SeqCst);
    let window = FeedWindow::new(source);
    let got = window.window(all_of(), &RANKED, seats(false, false)).await;
    assert!(matches!(got, Err(FeedError::Stopped)));
    assert!(window.memo.lock().unwrap().is_empty());
    let again = window.window(all_of(), &RANKED, seats(false, false)).await;
    assert_eq!(again.unwrap().len(), SIZE);
    assert_eq!(window.memo.lock().unwrap().len(), 1);
}
