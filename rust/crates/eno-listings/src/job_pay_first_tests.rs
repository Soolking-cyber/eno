//! Recorded from `job-pay-first.ts` by `w/shared-lib-24/oracle/pay.py`, and the cases of its own test file.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};

use eno_base::edition::EditionConfig;
use eno_core::edition_scope::DeskResolutionError;
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;
use crate::feed_window::{Diversity, SeatRow, SellerRank};

fn recorded(lines: &str) -> impl Iterator<Item = Vec<Value>> {
    lines
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
}

#[test]
fn a_job_states_its_pay_as_in_typescript() {
    let rows = include_str!("../tests/fixtures/shared-lib-24-pay-rows.jsonl");
    for case in recorded(rows) {
        let text = |key: &str| case[0][key].as_str().map(str::to_owned);
        let row = PayRow {
            id: text("id").unwrap(),
            title: text("title").unwrap(),
            price: case[0]["price"].as_f64().unwrap(),
            price_unit: text("priceUnit").unwrap(),
            attributes: text("attributes"),
            affiliate_url: text("affiliateUrl"),
        };
        assert_eq!(json!(states_pay(&row)), case[1], "{}", case[0]);
    }
}

fn config(allowed: &str) -> EditionConfig {
    EditionConfig::from_env(|key| {
        let value = match key {
            "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
            "VISA_SHOP_OWNER_EMAIL" | "TRIP_DESK_OWNER_EMAIL" => "desk@example.test",
            "MARKETPLACE_ALLOWED_OWNER_EMAILS" => allowed,
            _ => return None,
        };
        Some(value.to_owned())
    })
    .unwrap()
}

/// `SHARED_LIB_24_DB`: a database of `fleetdb`. The statements between two runs change what the first left.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_ids_are_those_of_typescript() {
    let url = std::env::var("SHARED_LIB_24_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let db = Db::connect(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off))
        .await
        .unwrap();
    // One session for the changes, because the first of them sets it.
    let mut session = PgConnection::connect(&url).await.unwrap();
    let runs = include_str!("../tests/fixtures/shared-lib-24-pay-runs.jsonl");
    for case in recorded(runs) {
        if case[0] == "sql" {
            let sql = sqlx::AssertSqlSafe(case[1].as_str().unwrap().to_owned());
            sqlx::raw_sql(sql).execute(&mut session).await.unwrap();
            continue;
        }
        let scope = EditionScope::new(db.clone(), &config(case[2].as_str().unwrap()));
        let got = match PaidJobs::new(db.clone(), scope).ids().await {
            Ok(ids) if ids.len() > 200 => {
                json!({ "n": ids.len(), "first": ids[..4], "last": ids[ids.len() - 4..] })
            }
            Ok(ids) => json!(*ids),
            Err(PaidJobsError::Read(ScopeError::Desk(error))) => {
                json!({ "error": error.to_string() })
            }
            Err(_) => json!({ "error": "db" }),
        };
        assert_eq!(got, case[3], "{}", case[1]);
    }
}

/// Answers from a list, one entry a read, then the last one for ever.
fn paid(answers: Vec<Result<Vec<&'static str>, ScopeError>>) -> (PaidJobs, Arc<AtomicUsize>) {
    let reads = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&reads);
    let jobs = PaidJobs::reading(move || {
        let n = count.fetch_add(1, Ordering::SeqCst);
        let answer = answers[n.min(answers.len() - 1)].clone();
        async move {
            tokio::task::yield_now().await;
            answer.map(|ids| ids.into_iter().map(str::to_owned).collect())
        }
        .boxed()
    });
    (jobs, reads)
}

fn down() -> ScopeError {
    ScopeError::Desk(DeskResolutionError {
        detail: "down".to_owned(),
        action: "read",
    })
}

#[tokio::test]
async fn the_ids_are_read_once_a_minute() {
    let (jobs, reads) = paid(vec![Ok(vec!["a"]), Ok(vec!["b"])]);
    let (one, two) = tokio::join!(jobs.ids(), jobs.ids());
    assert_eq!(one.unwrap()[..], *two.unwrap());
    assert_eq!(jobs.ids().await.unwrap()[..], ["a"]);
    assert_eq!(reads.load(Ordering::SeqCst), 1);

    jobs.memo.lock().unwrap().as_mut().unwrap().at -= TTL;
    assert_eq!(jobs.ids().await.unwrap()[..], ["b"]);
    assert_eq!(reads.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_failed_read_goes_to_all_who_wait_and_is_forgotten() {
    let (jobs, reads) = paid(vec![Err(down()), Ok(vec![])]);
    let (one, two) = tokio::join!(jobs.ids(), jobs.ids());
    assert!(one.is_err() && two.is_err());
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    assert!(jobs.ids().await.unwrap().is_empty());
    jobs.ids().await.unwrap();
    assert_eq!(reads.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_dropped_request_does_not_stop_the_read() {
    let (jobs, reads) = paid(vec![Ok(vec!["a"]), Ok(vec!["b"])]);
    assert!(jobs.ids().now_or_never().is_none());
    assert_eq!(jobs.ids().await.unwrap()[..], ["a"]);
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

#[derive(Clone, Debug, PartialEq)]
struct Card(&'static str);

impl SeatRow for Card {
    fn id(&self) -> &str {
        self.0
    }
    fn seller_id(&self) -> Option<&str> {
        Some("s")
    }
    fn price(&self) -> Option<f64> {
        None
    }
    fn title(&self) -> Option<&str> {
        None
    }
}

/// One seller with two jobs. Keeps the filters and seat rules it was asked with.
#[derive(Default)]
struct Feed {
    scoped: Mutex<Vec<(ListingWhere, bool)>>,
    dealt: Mutex<Vec<(bool, bool)>>,
    fails: bool,
}

fn takes(where_: &ListingWhere, id: &str) -> bool {
    let among = |ids: &[Scalar]| ids.contains(&Scalar::Text(id.to_owned()));
    match where_ {
        ListingWhere::And(all) => all.iter().all(|w| takes(w, id)),
        ListingWhere::Is(Column::Id, Test::In(ids)) => among(ids),
        ListingWhere::Is(Column::Id, Test::NotIn(ids)) => !among(ids),
        _ => true,
    }
}

impl Diversity<Card> for Feed {
    fn shared_seat_subcategories(&self) -> Vec<String> {
        Vec::new()
    }
    fn shared_seat_sellers(&self) -> Vec<Vec<String>> {
        Vec::new()
    }
    fn goods_category_slugs(&self) -> Vec<String> {
        Vec::new()
    }
    fn goods_seat_rows(&self) -> usize {
        0
    }
    fn is_second_hand_goods(&self, _: &Card) -> bool {
        false
    }
    fn merge_round_robin(&self, groups: Vec<Vec<Card>>) -> Vec<Card> {
        groups.concat()
    }
    fn split_repeated_covers(&self, rows: Vec<Card>) -> (Vec<Card>, Vec<Card>) {
        (rows, Vec::new())
    }
    fn diversify_by_seller(&self, rows: Vec<Card>, shared: bool, goods: bool) -> Vec<Card> {
        self.dealt.lock().unwrap().push((shared, goods));
        rows
    }
}

impl FeedSource for Feed {
    type Row = Card;
    type Error = String;

    fn scope(
        &self,
        w: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, String>> {
        self.scoped.lock().unwrap().push((w.clone(), teachers));
        let refused = self.fails && self.scoped.lock().unwrap().len() > 1;
        let answer = if refused {
            Err("down".to_owned())
        } else {
            Ok(w)
        };
        std::future::ready(answer).boxed()
    }
    fn rows(
        &self,
        w: ListingWhere,
        _: Arc<[ListingOrder]>,
        skip: usize,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<Card>, String>> {
        // By rank "b", which states no pay, stands first.
        let rows = ["b", "a"].into_iter().filter(|id| takes(&w, id));
        let rows = rows.skip(skip).take(take).map(Card).collect();
        std::future::ready(Ok(rows)).boxed()
    }
    fn seller_ranks(
        &self,
        _: ListingWhere,
        _: usize,
    ) -> BoxFuture<'_, Result<Vec<SellerRank>, String>> {
        std::future::ready(Ok(vec![("s".to_owned(), None)])).boxed()
    }
    fn best_rank(&self, _: ListingWhere) -> BoxFuture<'_, Result<Option<f64>, String>> {
        std::future::ready(Ok(None)).boxed()
    }
}

const ASKED: FeedOpts = FeedOpts {
    shared_seats: true,
    goods_seats: true,
    teachers: true,
    fresh: false,
};

fn active() -> ListingWhere {
    let active = Test::Equals(Scalar::Text("active".to_owned()));
    ListingWhere::Is(Column::Status, active)
}

#[tokio::test]
async fn paid_jobs_are_dealt_first_and_no_job_twice() {
    let source = Arc::new(Feed::default());
    let feed = FeedWindow::new(Arc::clone(&source));
    let (jobs, _) = paid(vec![Ok(vec!["a"])]);
    let head = jobs.first_head(&feed, active(), &[], ASKED).await.unwrap();
    assert_eq!(head, [Card("a"), Card("b")]);
    let ids = || vec![Scalar::Text("a".to_owned())];
    let with = |test| ListingWhere::And(vec![active(), ListingWhere::Is(Column::Id, test)]);
    assert_eq!(
        *source.scoped.lock().unwrap(),
        [
            (with(Test::In(ids())), true),
            (with(Test::NotIn(ids())), true)
        ]
    );
    assert_eq!(*source.dealt.lock().unwrap(), [(true, false); 2]);
}

#[tokio::test]
async fn without_a_paid_job_it_is_the_plain_head() {
    let source = Arc::new(Feed::default());
    let feed = FeedWindow::new(Arc::clone(&source));
    let (jobs, _) = paid(vec![Ok(vec![])]);
    let head = jobs.first_head(&feed, active(), &[], ASKED).await.unwrap();
    assert_eq!(head, [Card("b"), Card("a")]);
    assert_eq!(*source.scoped.lock().unwrap(), [(active(), true)]);
    assert_eq!(*source.dealt.lock().unwrap(), [(true, false)]);
}

#[tokio::test]
async fn any_failure_fails_the_head() {
    let source = Arc::new(Feed {
        fails: true,
        ..Feed::default()
    });
    let feed = FeedWindow::new(source);
    let (jobs, _) = paid(vec![Err(down()), Ok(vec!["a"])]);
    let refused = jobs.first_head(&feed, active(), &[], ASKED).await;
    assert!(matches!(refused, Err(JobsHeadError::Paid(_))));
    let refused = jobs.first_head(&feed, active(), &[], ASKED).await;
    assert_eq!(refused.unwrap_err().to_string(), "down");
}
