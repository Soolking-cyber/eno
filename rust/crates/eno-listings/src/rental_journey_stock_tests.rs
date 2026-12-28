//! Against what `oracle/stock.ts` recorded: the TypeScript on a real database, each query with its filter and its answer.
#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;
use eno_core::edition_scope::SellerFilter;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::Semaphore;

const PURE: &str = include_str!("../tests/fixtures/gap-lib-3-stock-pure.jsonl");
const STOCK: &str = include_str!("../tests/fixtures/gap-lib-3-stock.jsonl");

/// Prisma's words for a filter, as far as this file uses them. A district is its slug.
fn prisma(filter: &ListingWhere) -> Value {
    let all = |list: &[ListingWhere]| list.iter().map(prisma).collect::<Vec<_>>();
    match filter {
        ListingWhere::And(list) => json!({ "AND": all(list) }),
        ListingWhere::Or(list) => json!({ "OR": all(list) }),
        ListingWhere::Not(one) => json!({ "NOT": prisma(one) }),
        ListingWhere::CategorySlug(slugs) => json!({ "category": { "slug": slugs[0] } }),
        ListingWhere::Is(column, test) => {
            let column = match column {
                Column::Verified => "verified",
                Column::Status => "status",
                Column::SellerId => "sellerId",
                Column::CategoryId => "categoryId",
                Column::SubcategorySlug => "subcategorySlug",
                Column::Price => "price",
                Column::City => "city",
                Column::Location => "location",
                Column::District => "district",
                Column::Attributes => "attributes",
                Column::FacetTokens => "facetTokens",
                Column::PostedAt => "postedAt",
                Column::AffiliateUrl => "affiliateUrl",
                other => panic!("{other:?}"),
            };
            let one = |value: &Scalar| match value {
                Scalar::Flag(flag) => json!(flag),
                Scalar::Text(text) => json!(text),
                Scalar::Whole(n) => json!(n),
                Scalar::Number(n) => json!(f64::from(*n)),
                Scalar::Time(at) => json!(at),
            };
            let list = |values: &[Scalar]| values.iter().map(one).collect::<Vec<_>>();
            let test = match test {
                Test::Null => Value::Null,
                Test::Equals(value) => one(value),
                Test::Differs(value) => json!({ "not": one(value) }),
                Test::In(values) => json!({ "in": list(values) }),
                Test::NotIn(values) => json!({ "notIn": list(values) }),
                Test::AtLeast(value) => json!({ "gte": one(value) }),
                Test::AtMost(value) => json!({ "lte": one(value) }),
                Test::Contains {
                    text,
                    any_case: false,
                } => json!({ "contains": text }),
                other => panic!("{other:?}"),
            };
            json!({ column: test })
        }
    }
}

/// The recorded answers of one probe, by filter; `asked` keeps what the probe asked.
#[derive(Default)]
struct Recorded {
    answers: HashMap<String, Value>,
    in_words: bool,
    asked: Mutex<Vec<String>>,
}

impl Recorded {
    fn answer(&self, where_: &Value) -> Result<Value, String> {
        let words = stringify(where_).unwrap();
        let key = if self.in_words {
            words.clone()
        } else {
            let hash = Sha256::digest(words.as_bytes());
            hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
        };
        self.asked.lock().unwrap().push(key.clone());
        let answer = self.answers.get(&key).cloned();
        answer.ok_or(format!("not asked by TypeScript: {words}"))
    }
}

fn head_scope(head: &Value) -> ListingScope {
    ListingScope {
        seller: Some(SellerFilter {
            r#in: None,
            not_in: serde_json::from_value(head["scope"]["notIn"].clone()).unwrap(),
        }),
        category_not: head["scope"]["categoryNot"].as_str().map(str::to_owned),
    }
}

fn head() -> Value {
    serde_json::from_str(STOCK.lines().next().unwrap()).unwrap()
}

impl StockSource for Recorded {
    type Error = String;

    fn scope<'a>(
        &'a self,
        _: Option<&'a RequestMemo>,
    ) -> BoxFuture<'a, Result<ListingScope, String>> {
        Box::pin(async { Ok(head_scope(&head())) })
    }

    fn district<'a>(
        &'a self,
        _: Option<&'a RequestMemo>,
        slug: &'a str,
    ) -> BoxFuture<'a, Result<Option<ListingWhere>, String>> {
        let mark = is(Column::District, Test::Equals(text(slug)));
        Box::pin(async move { Ok((slug != "all").then_some(mark)) })
    }

    fn count(&self, where_: ListingWhere) -> BoxFuture<'_, Result<i64, String>> {
        Box::pin(async move { Ok(self.answer(&prisma(&where_))?.as_i64().unwrap()) })
    }

    fn cheapest(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Option<f64>, String>> {
        Box::pin(async move { Ok(self.answer(&json!({ "min": prisma(&where_) }))?.as_f64()) })
    }
}

/// A state as recorded; `None` for a budget that [`ConfirmedBudget`] refuses.
fn state(v: &Value) -> Option<JourneyState> {
    Some(JourneyState {
        district: v["district"].as_str().map(str::to_owned),
        kind: serde_json::from_value(v["kind"].clone()).unwrap(),
        budget: match v["budget"].as_i64() {
            Some(vnd) => Some(ConfirmedBudget::new(vnd)?),
            None => None,
        },
    })
}

fn slugs(v: &Value) -> Option<Vec<String>> {
    serde_json::from_value(v.clone()).unwrap()
}

/// `GAP_LIB_3_STOCK`: the unpacked full recording, with the filters in words.
#[tokio::test]
async fn the_same_questions_and_answers_as_typescript() {
    let full = std::env::var("GAP_LIB_3_STOCK").ok();
    let recording = full.map_or_else(
        || STOCK.to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let mut lines = recording.lines();
    let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(json!(*KNOWN), head["slugs"]);
    assert_eq!(json!(FRESH_DAYS), head["freshDays"]);
    let now = head["now"].as_i64().unwrap();
    let mut seen = 0;
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        let in_words = case["filters"].is_array();
        let asked = &case[if in_words { "filters" } else { "asked" }];
        let asked = asked.as_array().unwrap();
        let key = |a: &Value| a[0].as_str().unwrap().to_owned();
        let stock = RentalStock::new(Recorded {
            answers: asked.iter().map(|a| (key(a), a[1].clone())).collect(),
            in_words,
            asked: Mutex::default(),
        });
        let nearby = slugs(&case["nearby"]);
        let state = state(&case["state"]).unwrap();
        let ours = stock.probe(None, &state, nearby.as_deref(), now).await;
        let ours = ours.unwrap_or_else(|e| panic!("{e}\n{}", case["state"]));
        assert_eq!(
            stringify(&ours).unwrap(),
            stringify(&case["out"]).unwrap(),
            "{}",
            case["state"]
        );
        let mut ours = stock.inner.source.asked.lock().unwrap().clone();
        let mut theirs: Vec<String> = asked.iter().map(key).collect();
        ours.sort();
        theirs.sort();
        assert_eq!(ours, theirs, "{}", case["state"]);
        seen += 1;
    }
    assert!(seen > 150, "{seen}");
}

#[test]
fn every_recorded_call() {
    let mut seen = 0;
    for line in PURE.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        if let Some(budget) = case["budget"].as_f64() {
            let ours = confirmed_budget(budget);
            assert_eq!(json!(ours), case["out"], "{line}");
            if budget.fract() == 0.0 && budget.abs() < 1e15 {
                let same = ours.is_some_and(|vnd| vnd as f64 == budget);
                assert_eq!(ConfirmedBudget::new(budget as i64).is_some(), same);
            }
        } else if case["kind"].is_string() {
            let kind: RentCheckKind = serde_json::from_value(case["kind"].clone()).unwrap();
            assert_eq!(json!(kind.as_str()), case["kind"]);
            assert_eq!(json!(adjacent_kinds(kind)), case["out"], "{line}");
        } else if let Some(now) = case["now"].as_i64() {
            let ours = fresh_cutoffs(now).unwrap();
            let long = ours.long.iter().map(|(ids, at)| json!([ids, at.millis()]));
            let long: Vec<Value> = long.collect();
            assert_eq!(json!([ours.default.millis(), long]), case["out"], "{line}");
        } else if case["key"].is_string() {
            let state = state(&case["state"]).unwrap();
            let nearby = slugs(&case["nearby"]);
            assert_eq!(
                json!(stock_cache_key(&state, nearby.as_deref())),
                case["key"]
            );
            let search = &case["search"];
            let ours = journey_search(&state);
            assert_eq!(json!(ours.category), search["category"]);
            assert_eq!(json!(ours.subcategory), search["subcategory"]);
            assert_eq!(json!(ours.district), search["district"], "{line}");
            assert_eq!(ours.price_max, search["priceMax"].as_f64(), "{line}");
            let attrs: serde_json::Map<String, Value> =
                ours.attrs.into_iter().map(|(k, v)| (k, json!(v))).collect();
            let theirs = search["attrs"].as_object().cloned();
            assert_eq!(attrs, theirs.unwrap_or_default(), "{line}");
            let rest = [
                ours.brand,
                ours.model,
                ours.listing_type,
                ours.q,
                ours.condition,
            ];
            assert!(rest.iter().all(Option::is_none) && ours.price_min.is_none());
        } else {
            assert_eq!(case["cached"][0][1]["revalidate"], FRESH_FOR.as_secs());
        }
        seen += 1;
    }
    assert!(seen > 500, "{seen}");
    for refused in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(confirmed_budget(refused), None);
    }
    assert_eq!(fresh_cutoffs(i64::MIN), None);
    assert_eq!(fresh_cutoffs(i64::MAX), None);
}

/// Counts what is asked and can wait, fail or panic.
struct Fake {
    counts: AtomicUsize,
    running: AtomicUsize,
    most: AtomicUsize,
    /// `'f'` fails, `'p'` panics.
    mode: Mutex<char>,
    gate: Semaphore,
}

impl Fake {
    fn new(places: usize) -> Self {
        Self {
            counts: AtomicUsize::new(0),
            running: AtomicUsize::new(0),
            most: AtomicUsize::new(0),
            mode: Mutex::new(' '),
            gate: Semaphore::new(places),
        }
    }

    async fn read(&self) -> Result<i64, String> {
        let running = self.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(running, Ordering::SeqCst);
        tokio::task::yield_now().await;
        let _open = self.gate.acquire().await.unwrap();
        self.running.fetch_sub(1, Ordering::SeqCst);
        let n = self.counts.fetch_add(1, Ordering::SeqCst) + 1;
        let mode = *self.mode.lock().unwrap();
        match mode {
            'f' => Err("the database is away".to_owned()),
            'p' => panic!("on purpose"),
            _ => Ok(i64::try_from(n).unwrap()),
        }
    }
}

impl StockSource for Fake {
    type Error = String;

    fn scope<'a>(
        &'a self,
        _: Option<&'a RequestMemo>,
    ) -> BoxFuture<'a, Result<ListingScope, String>> {
        Box::pin(async { Ok(head_scope(&head())) })
    }

    fn district<'a>(
        &'a self,
        _: Option<&'a RequestMemo>,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Option<ListingWhere>, String>> {
        Box::pin(async { Ok(None) })
    }

    fn count(&self, _: ListingWhere) -> BoxFuture<'_, Result<i64, String>> {
        Box::pin(self.read())
    }

    fn cheapest(&self, _: ListingWhere) -> BoxFuture<'_, Result<Option<f64>, String>> {
        Box::pin(async { self.read().await.map(|n| Some(n as f64)) })
    }
}

/// One count and nothing else.
fn city() -> JourneyState {
    JourneyState::default()
}

async fn until(done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("it did not happen");
}

#[tokio::test]
async fn at_most_four_reads_at_once_and_any_failure_is_the_answer() {
    let stock = RentalStock::new(Fake::new(100));
    let state = JourneyState {
        district: Some("phu-nhuan".to_owned()),
        kind: Some(RentCheckKind::Br1),
        budget: ConfirmedBudget::new(12_000_000),
    };
    let now = DbTime::now().millis();
    let probe = stock.probe(None, &state, None, now).await.unwrap();
    assert_eq!((probe.nearby.len(), probe.adjacent.len()), (5, 2));
    let source = &stock.inner.source;
    assert_eq!(source.counts.load(Ordering::SeqCst), 10);
    assert_eq!(source.most.load(Ordering::SeqCst), 4);
    *source.mode.lock().unwrap() = 'f';
    let failed = stock.probe(None, &state, None, now).await;
    assert!(matches!(failed, Err(StockError::Source(_))));
    let no_time = stock.probe(None, &state, None, i64::MAX).await;
    assert!(matches!(no_time, Err(StockError::Time)));
}

#[tokio::test]
async fn callers_share_a_probe_and_one_who_leaves_does_not_end_it() {
    let stock = RentalStock::new(Fake::new(0));
    let state = city();
    let hurried = stock.probe_cached(&state, None);
    let hurried = tokio::time::timeout(Duration::from_millis(20), hurried);
    assert!(hurried.await.is_err());
    let (first, second) = (stock.clone(), stock.clone());
    let first = tokio::spawn(async move { first.probe_cached(&city(), None).await.unwrap() });
    let second = tokio::spawn(async move { second.probe_cached(&city(), None).await.unwrap() });
    tokio::time::sleep(Duration::from_millis(20)).await;
    stock.inner.source.gate.add_permits(100);
    assert_eq!(first.await.unwrap().exact, 1);
    assert_eq!(second.await.unwrap().exact, 1);
    // Another key is another probe, and what is kept is not asked again.
    let other = stock.probe_cached(&city(), Some(&[])).await.unwrap();
    assert_eq!(other.exact, 2);
    assert_eq!(stock.probe_cached(&city(), None).await.unwrap().exact, 1);
    assert!(stock.inner.memory().running.is_empty());
}

#[tokio::test]
async fn old_counts_are_served_while_new_ones_are_read() {
    let stock = RentalStock::with(Fake::new(100), Duration::ZERO);
    let source = &stock.inner.source;
    let ask = async || stock.probe_cached(&city(), None).await;
    let asked = |n| move || source.counts.load(Ordering::SeqCst) == n;
    let idle = || stock.inner.memory().running.is_empty();
    assert_eq!(ask().await.unwrap().exact, 1);
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!(ask().await.unwrap().exact, 1);
    until(asked(2)).await;
    until(idle).await;
    // A failed refresh keeps the old counts, a panic as well.
    for (mode, reads) in [('f', 3), ('p', 4)] {
        *source.mode.lock().unwrap() = mode;
        assert_eq!(ask().await.unwrap().exact, 2);
        until(asked(reads)).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    *source.mode.lock().unwrap() = ' ';
    assert_eq!(ask().await.unwrap().exact, 2);
    until(asked(5)).await;
    until(idle).await;
    assert_eq!(ask().await.unwrap().exact, 5);
}

#[tokio::test]
async fn a_failure_is_not_remembered() {
    let stock = RentalStock::new(Fake::new(100));
    let source = &stock.inner.source;
    let ask = async || stock.probe_cached(&city(), None).await;
    *source.mode.lock().unwrap() = 'f';
    assert_eq!(ask().await.unwrap_err().to_string(), "the database is away");
    *source.mode.lock().unwrap() = 'p';
    assert!(matches!(ask().await, Err(StockError::Stopped)));
    *source.mode.lock().unwrap() = ' ';
    assert_eq!(ask().await.unwrap().exact, 3);
}

#[tokio::test]
async fn the_oldest_counts_are_let_go() {
    let stock = RentalStock::new(Fake::new(100));
    let one = Arc::new(StockProbe::default());
    for n in 0..KEPT_MAX {
        let entry = (Instant::now(), Arc::clone(&one));
        stock.inner.memory().kept.insert(n.to_string(), entry);
    }
    stock.probe_cached(&city(), None).await.unwrap();
    let memory = stock.inner.memory();
    assert_eq!(memory.kept.len(), KEPT_MAX);
    assert!(!memory.kept.contains_key("0") && memory.kept.contains_key("1"));
}
