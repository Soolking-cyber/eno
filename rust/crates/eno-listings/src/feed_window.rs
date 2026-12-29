//! `src/lib/feed-window.ts`; unit `shared:lib#18`, note `shared-lib-18.md`.
//!
//! The default feed's window, chosen so that it holds more than one seller, its memo, and the pages after it.
//!
//! The rows, the queries, the edition's scope and the seat rules are other units' files, so they come in through
//! [`FeedSource`]: every predicate is written here as a [`ListingWhere`]. `select` of the TypeScript is the row type.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

#[cfg(test)]
mod tests;

use crate::question::Mark;
use eno_base::listing_where::{Column, ListingOrder, ListingWhere, OrderColumn, Scalar, Test};
use eno_db::BoxFuture;
use futures_util::future::{FutureExt, Shared};
use futures_util::stream::{self, StreamExt};
use indexmap::{IndexMap, IndexSet};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::{Debug, Display};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::time::Instant;

/// `FEED_DIVERSITY_WINDOW`.
const SIZE: usize = 60;
/// `MAX_SELLER_FANOUT`: the number of sellers the window asks for.
const MAX_SELLER_FANOUT: usize = 12;
const WINDOW_TTL: Duration = Duration::from_secs(60);
const WINDOW_CACHE_MAX: usize = 32;
/// Upper bound on the rows one shared seat interleaves.
const CATALOGUE_FETCH: usize = 240;
/// Below this many repeats from one seller its rows are only reordered, with no extra query.
const COVER_REPEATS_WORTH_A_QUERY: usize = 6;
/// Decision 5: work that fans out holds at most this many of the pool's places.
const FAN_OUT: usize = 4;

/// What the window reads of a card row.
pub trait SeatRow: Clone + Send + Sync + 'static {
    fn id(&self) -> &str;
    fn seller_id(&self) -> Option<&str>;
    fn price(&self) -> Option<f64>;
    fn title(&self) -> Option<&str>;
}

/// The seat rules of `feed-diversity.ts` (unit `shared:lib#17`).
pub trait Diversity<R>: Send + Sync {
    /// `SHARED_SEAT_SUBCATEGORIES`.
    fn shared_seat_subcategories(&self) -> Vec<String>;
    /// The lists of `SHARED_SEAT_SELLERS`, in their order.
    fn shared_seat_sellers(&self) -> Vec<Vec<String>>;
    /// `GOODS_CATEGORY_SLUGS`.
    fn goods_category_slugs(&self) -> Vec<String>;
    /// `GOODS_SEAT_ROWS`.
    fn goods_seat_rows(&self) -> usize;
    fn is_second_hand_goods(&self, row: &R) -> bool;
    fn merge_round_robin(&self, groups: Vec<Vec<R>>) -> Vec<R>;
    /// `(distinct, repeats)`, each in the order the rows came.
    fn split_repeated_covers(&self, rows: Vec<R>) -> (Vec<R>, Vec<R>);
    fn diversify_by_seller(&self, rows: Vec<R>, shared_seats: bool, goods_seats: bool) -> Vec<R>;
}

/// One seller of the grouping: its id and `MAX(rankScore)`.
pub type SellerRank = (String, Option<f64>);

/// The reads of `"Listing"`. Every order ends in the primary key.
pub trait FeedSource: Diversity<Self::Row> + 'static {
    type Row: SeatRow;
    type Error: Debug + Display + Send + Sync + 'static;

    /// `scopedListingWhere(where, teachers ? { teachers: true } : undefined)`.
    fn scope(
        &self,
        where_: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, Self::Error>>;

    fn rows(
        &self,
        where_: ListingWhere,
        order: Arc<[ListingOrder]>,
        skip: usize,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<Self::Row>, Self::Error>>;

    /// `groupBy sellerId`, `MAX(rankScore)`, ordered by that maximum and then `sellerId`, both descending.
    fn seller_ranks(
        &self,
        where_: ListingWhere,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<SellerRank>, Self::Error>>;

    /// `MAX(rankScore)`; `None` where no row matches.
    fn best_rank(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Option<f64>, Self::Error>>;

    /// An error that must not become the undiversified window: no place in the pool in time (decision 5).
    fn is_fatal(&self, _error: &Self::Error) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FeedOpts {
    pub shared_seats: bool,
    pub goods_seats: bool,
    pub teachers: bool,
    pub fresh: bool,
}

#[derive(Debug)]
pub enum FeedError<E> {
    Source(Arc<E>),
    /// The task that built the window ended without an answer.
    Stopped,
}

impl<E> Clone for FeedError<E> {
    fn clone(&self) -> Self {
        match self {
            Self::Source(e) => Self::Source(Arc::clone(e)),
            Self::Stopped => Self::Stopped,
        }
    }
}

impl<E: Display> Display for FeedError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Source(e) => e.fmt(f),
            Self::Stopped => f.write_str("[feed-window] the window was not built"),
        }
    }
}

impl<E: Debug + Display> std::error::Error for FeedError<E> {}

fn source<E>(e: E) -> FeedError<E> {
    FeedError::Source(Arc::new(e))
}

/// A built window and whether it may be remembered.
struct Built<R> {
    rows: Vec<R>,
    diverse: bool,
}

type Rows<S> = Result<Arc<Vec<<S as FeedSource>::Row>>, FeedError<<S as FeedSource>::Error>>;

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    scoped: ListingWhere,
    order: Arc<[ListingOrder]>,
    shared_seats: bool,
    goods_seats: bool,
}

struct Entry<S: FeedSource> {
    at: Instant,
    rows: Shared<BoxFuture<'static, Rows<S>>>,
}

/// In the order of the last use or refresh: the first is evicted.
type Memo<S> = Arc<Mutex<IndexMap<Mark, Entry<S>>>>;

/// Takes a key out of the memo when it is dropped, unless the key was taken from it: neither a failure, nor a fallback window, nor a
/// build that panicked stays.
struct Forget<S: FeedSource> {
    memo: Memo<S>,
    key: Option<Mark>,
}

impl<S: FeedSource> Drop for Forget<S> {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            self.memo
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .shift_remove(&key);
        }
    }
}

/// The window and its memo. The server keeps one.
pub struct FeedWindow<S: FeedSource> {
    source: Arc<S>,
    memo: Memo<S>,
}

impl<S: FeedSource> Debug for FeedWindow<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FeedWindow")
    }
}

impl<S: FeedSource> FeedWindow<S> {
    #[must_use]
    pub fn new(source: Arc<S>) -> Self {
        Self {
            source,
            memo: Arc::default(),
        }
    }

    /// `diverseFeedWindow`.
    ///
    /// # Errors
    /// The scope, the single query or the top-up failed, or a read failed for want of a place in the pool.
    pub async fn window(
        &self,
        where_: ListingWhere,
        order: &[ListingOrder],
        o: FeedOpts,
    ) -> Result<Vec<S::Row>, FeedError<S::Error>> {
        let scoped = self
            .source
            .scope(where_, o.teachers)
            .await
            .map_err(source)?;
        let key = Key {
            scoped,
            order: order.into(),
            shared_seats: o.shared_seats,
            goods_seats: o.goods_seats,
        };
        if o.fresh {
            // Neither reads nor writes the memo: a purged row must not come back.
            let built = build(&*self.source, &key).await.map_err(source)?;
            return Ok(built.rows);
        }
        let rows = self.shared(key);
        rows.await.map(|rows| rows.as_ref().clone())
    }

    /// The memo's entry for `key`, built in a task of its own so that a dropped request cannot stop it.
    fn shared(&self, key: Key) -> Shared<BoxFuture<'static, Rows<S>>> {
        let mark = Mark::of(&key);
        let mut memo = self.memo.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(hit) = memo.get(&mark)
            && hit.at.elapsed() < WINDOW_TTL
        {
            // A hit moves the key but does not refresh `at`.
            let rows = hit.rows.clone();
            if let Some(entry) = memo.shift_remove(&mark) {
                memo.insert(mark, entry);
            }
            return rows;
        }
        let at = Instant::now();
        let (src, table) = (Arc::clone(&self.source), Arc::clone(&self.memo));
        let task = tokio::spawn(async move {
            // The lock is free only after the entry is in.
            let mut unless_diverse = Forget {
                memo: table,
                key: Some(mark),
            };
            let built = build(&*src, &key).await;
            if built.as_ref().is_ok_and(|b| b.diverse) {
                unless_diverse.key = None;
            }
            built.map(|b| Arc::new(b.rows)).map_err(source)
        });
        let rows = async move { task.await.unwrap_or(Err(FeedError::Stopped)) }
            .boxed()
            .shared();
        memo.shift_remove(&mark);
        memo.retain(|_, entry| entry.at.elapsed() < WINDOW_TTL);
        if memo.len() >= WINDOW_CACHE_MAX {
            memo.shift_remove_index(0);
        }
        memo.insert(
            mark,
            Entry {
                at,
                rows: rows.clone(),
            },
        );
        rows
    }

    /// `diverseFeedHead`: the window dealt by the seat rules. The deal is not remembered.
    ///
    /// # Errors
    /// As [`FeedWindow::window`].
    pub async fn head(
        &self,
        where_: ListingWhere,
        order: &[ListingOrder],
        o: FeedOpts,
    ) -> Result<Vec<S::Row>, FeedError<S::Error>> {
        let window = self.window(where_, order, o).await?;
        Ok(self
            .source
            .diversify_by_seller(window, o.shared_seats, o.goods_seats))
    }
}

fn and(all: Vec<ListingWhere>) -> ListingWhere {
    ListingWhere::And(all)
}

fn is(column: Column, test: Test) -> ListingWhere {
    ListingWhere::Is(column, test)
}

fn texts<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<Scalar> {
    values
        .into_iter()
        .map(|v| Scalar::Text(v.to_owned()))
        .collect()
}

fn equals(column: Column, value: &str) -> ListingWhere {
    is(column, Test::Equals(Scalar::Text(value.to_owned())))
}

/// `id: { notIn: rows.map(r => r.id) }`
fn not_among<'a, R: SeatRow>(rows: impl IntoIterator<Item = &'a R>) -> ListingWhere {
    is(
        Column::Id,
        Test::NotIn(texts(rows.into_iter().map(SeatRow::id))),
    )
}

/// A failure that may be hidden behind a lesser window: it is logged, unless it is fatal.
fn survivable<S: FeedSource, T>(
    src: &S,
    result: Result<T, S::Error>,
    what: &str,
) -> Result<Option<T>, S::Error> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if src.is_fatal(&e) => Err(e),
        Err(e) => {
            tracing::error!("[feed-window] {what}: {e}");
            Ok(None)
        }
    }
}

/// `Promise.all` with [`FAN_OUT`] at a time.
async fn all<'a, T: Send + 'a>(calls: Vec<BoxFuture<'a, T>>) -> Vec<T> {
    stream::iter(calls).buffered(FAN_OUT).collect().await
}

async fn build<S: FeedSource>(src: &S, key: &Key) -> Result<Built<S::Row>, S::Error> {
    let built = build_window(src, key).await?;
    let built = vary_covers(src, key, built).await?;
    if key.goods_seats {
        with_goods_candidates(src, key, built).await
    } else {
        Ok(built)
    }
}

/// One definition per shared seat: its clause, and whether a free row leads inside it.
struct Seat {
    clause: ListingWhere,
    free_first: bool,
    best: f64,
}

async fn single<S: FeedSource>(src: &S, key: &Key) -> Result<Built<S::Row>, S::Error> {
    let rows = src
        .rows(key.scoped.clone(), Arc::clone(&key.order), 0, SIZE)
        .await?;
    Ok(Built {
        rows,
        diverse: false,
    })
}

/// `buildWindow`.
async fn build_window<S: FeedSource>(src: &S, key: &Key) -> Result<Built<S::Row>, S::Error> {
    let ranks = key
        .order
        .first()
        .is_some_and(|o| o.column == OrderColumn::RankScore && o.descending);
    if !ranks {
        return single(src, key).await;
    }
    let scoped = &key.scoped;
    let mut seller_scope = scoped.clone();
    let mut definitions: Vec<(ListingWhere, bool)> = Vec::new();
    if key.shared_seats {
        let subcategories = src.shared_seat_subcategories();
        let sellers = src.shared_seat_sellers();
        let subcategories = || texts(subcategories.iter().map(String::as_str));
        // `NULL NOT IN (…)` is NULL, so a row without a subcategory is named.
        seller_scope = and(vec![
            scoped.clone(),
            ListingWhere::Or(vec![
                is(Column::SubcategorySlug, Test::Null),
                is(Column::SubcategorySlug, Test::NotIn(subcategories())),
            ]),
            is(
                Column::SellerId,
                Test::NotIn(texts(sellers.iter().flatten().map(String::as_str))),
            ),
        ]);
        definitions.push((is(Column::SubcategorySlug, Test::In(subcategories())), true));
        for ids in &sellers {
            let ids = texts(ids.iter().map(String::as_str));
            definitions.push((is(Column::SellerId, Test::In(ids)), false));
        }
    }

    let ranked = src
        .seller_ranks(seller_scope.clone(), MAX_SELLER_FANOUT)
        .await;
    let what = "seller groupBy failed — serving the undiversified window";
    let Some(sellers) = survivable(src, ranked, what)? else {
        return single(src, key).await;
    };

    let calls = definitions
        .iter()
        .map(|(clause, _)| src.best_rank(and(vec![scoped.clone(), clause.clone()])))
        .collect();
    let mut seats = Vec::new();
    let mut failed = false;
    for (best, (clause, free_first)) in all(calls).await.into_iter().zip(definitions) {
        let what = "catalogue aggregate failed — serving the undiversified window";
        match survivable(src, best, what)? {
            None => failed = true,
            Some(None) => {}
            Some(Some(best)) => seats.push(Seat {
                clause,
                free_first,
                best,
            }),
        }
    }
    let groups_wanted = sellers.len() + seats.len();
    if failed || groups_wanted < 2 {
        return single(src, key).await;
    }
    let per_seller = SIZE.div_ceil(groups_wanted) + 2;

    // All of the fan-out or none of it.
    let mut calls = Vec::with_capacity(groups_wanted);
    for (seller, _) in &sellers {
        let where_ = and(vec![seller_scope.clone(), equals(Column::SellerId, seller)]);
        calls.push(src.rows(where_, Arc::clone(&key.order), 0, per_seller));
    }
    for seat in &seats {
        let where_ = and(vec![scoped.clone(), seat.clause.clone()]);
        calls.push(src.rows(where_, Arc::clone(&key.order), 0, CATALOGUE_FETCH));
    }
    let answers: Result<Vec<Vec<S::Row>>, S::Error> = all(calls).await.into_iter().collect();
    let what = "seller fan-out failed — serving the undiversified window";
    let Some(mut candidates) = survivable(src, answers, what)? else {
        return single(src, key).await;
    };
    for (rows, seat) in candidates.iter_mut().skip(sellers.len()).zip(&seats) {
        let mut dealt = seat_order(std::mem::take(rows), seat.free_first, |groups| {
            src.merge_round_robin(groups)
        });
        dealt.truncate(per_seller);
        *rows = dealt;
    }

    // A shared seat is placed by its best row among the sellers: stable, sellers first on a tie.
    if !seats.is_empty() {
        let bests = sellers
            .iter()
            .map(|(_, best)| best.unwrap_or(f64::NEG_INFINITY))
            .chain(seats.iter().map(|s| s.best));
        let mut placed: Vec<(f64, Vec<S::Row>)> = bests.zip(candidates).collect();
        placed.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        candidates = placed.into_iter().map(|(_, rows)| rows).collect();
    }
    candidates.retain(|rows| !rows.is_empty());
    // A window earns the flag by holding more than one seller.
    let diverse = candidates.len() >= 2;
    let mut merged = src.merge_round_robin(candidates);
    if merged.len() >= SIZE {
        merged.truncate(SIZE);
    } else {
        let have: IndexSet<&str> = merged.iter().map(SeatRow::id).collect();
        let where_ = and(vec![
            scoped.clone(),
            is(Column::Id, Test::NotIn(texts(have))),
        ]);
        let top = src
            .rows(where_, Arc::clone(&key.order), 0, SIZE - merged.len())
            .await?;
        merged.extend(top);
    }
    Ok(Built {
        rows: merged,
        diverse,
    })
}

/// `r.sellerId ?? row:{id}`
fn seller_key<R: SeatRow>(row: &R) -> (bool, &str) {
    match row.seller_id() {
        Some(seller) => (true, seller),
        None => (false, row.id()),
    }
}

/// `varyCovers`: each seller shows different photos before repeating one, inside the places it already holds.
async fn vary_covers<S: FeedSource>(
    src: &S,
    key: &Key,
    window: Built<S::Row>,
) -> Result<Built<S::Row>, S::Error> {
    let mut by_seller: IndexMap<(bool, &str), Vec<S::Row>> = IndexMap::new();
    for row in &window.rows {
        by_seller
            .entry(seller_key(row))
            .or_default()
            .push(row.clone());
    }
    let split: Vec<_> = by_seller
        .into_iter()
        .map(|(seller, rows)| {
            let count = rows.len();
            (seller, count, src.split_repeated_covers(rows))
        })
        .collect();
    if split.iter().all(|(_, _, (_, repeats))| repeats.is_empty()) {
        return Ok(window);
    }

    // Not a shared seat's sellers: their rows are dealt as one catalogue.
    let shared: HashSet<String> = src.shared_seat_sellers().into_iter().flatten().collect();
    let mut calls = Vec::new();
    for ((_, seller), _, (_, repeats)) in &split {
        if repeats.len() < COVER_REPEATS_WORTH_A_QUERY || shared.contains(*seller) {
            continue;
        }
        let titles: IndexSet<&str> = repeats
            .iter()
            .filter_map(SeatRow::title)
            .filter(|t| !t.is_empty())
            .collect();
        let where_ = and(vec![
            key.scoped.clone(),
            not_among(&window.rows),
            equals(Column::SellerId, seller),
            is(Column::Title, Test::NotIn(texts(titles))),
        ]);
        calls.push(src.rows(where_, Arc::clone(&key.order), 0, repeats.len()));
    }
    let mut more = Vec::new();
    for found in all(calls).await {
        let what = "cover top-up failed — serving the reordered window";
        more.extend(survivable(src, found, what)?.unwrap_or_default());
    }

    let mut queues: HashMap<(bool, &str), VecDeque<S::Row>> = HashMap::new();
    for (seller, count, (distinct, repeats)) in split {
        let extra = more
            .iter()
            .filter(|r| seller_key(*r) == seller)
            .take(repeats.len())
            .cloned();
        // A top-up row can carry a cover already shown, so the candidates are split again.
        let candidates = distinct.into_iter().chain(extra).collect();
        let (first, then) = src.split_repeated_covers(candidates);
        let queue = first.into_iter().chain(then).chain(repeats).take(count);
        queues.insert(seller, queue.collect());
    }
    let rows = window
        .rows
        .iter()
        .map(|row| {
            queues
                .get_mut(&seller_key(row))
                .and_then(VecDeque::pop_front)
                .unwrap_or_else(|| row.clone())
        })
        .collect();
    Ok(Built {
        rows,
        diverse: window.diverse,
    })
}

/// `withGoodsCandidates`: the best goods row of each best-ranked goods seller the window lacks, appended.
async fn with_goods_candidates<S: FeedSource>(
    src: &S,
    key: &Key,
    base: Built<S::Row>,
) -> Result<Built<S::Row>, S::Error> {
    // A window short of its size is the whole catalogue.
    if base.rows.len() < SIZE {
        return Ok(base);
    }
    let found = goods_rows(src, key, &base.rows).await;
    let what = "goods-seat candidates failed — serving the window without them, unmemoized";
    let Some(more) = survivable(src, found, what)? else {
        return Ok(Built {
            rows: base.rows,
            diverse: false,
        });
    };
    let mut rows = base.rows;
    rows.extend(more);
    Ok(Built {
        rows,
        diverse: base.diverse,
    })
}

/// The rows to append to the window.
async fn goods_rows<S: FeedSource>(
    src: &S,
    key: &Key,
    rows: &[S::Row],
) -> Result<Vec<S::Row>, S::Error> {
    let in_window: Vec<&S::Row> = rows
        .iter()
        .filter(|r| src.is_second_hand_goods(r))
        .collect();
    let sellers: HashSet<Option<&str>> = in_window.iter().map(|r| r.seller_id()).collect();
    let wanted = src.goods_seat_rows();
    if sellers.len() >= wanted {
        return Ok(Vec::new());
    }
    let slugs = src.goods_category_slugs();
    let goods = and(vec![
        key.scoped.clone(),
        and(vec![
            equals(Column::ListingType, "sell"),
            equals(Column::Condition, "used"),
            ListingWhere::CategorySlug(slugs),
        ]),
    ]);
    let top = src
        .seller_ranks(goods.clone(), wanted + sellers.len())
        .await?;
    let lacking = top
        .iter()
        .map(|(seller, _)| seller.as_str())
        .filter(|s| !sellers.contains(&Some(*s)))
        .take(wanted - sellers.len());
    // Not in the window even here: a row re-typed between the two reads would be served twice.
    let calls = lacking
        .map(|seller| {
            let where_ = and(vec![
                goods.clone(),
                equals(Column::SellerId, seller),
                not_among(rows),
            ]);
            src.rows(where_, Arc::clone(&key.order), 0, 1)
        })
        .collect();
    let mut firsts = Vec::new();
    for found in all(calls).await {
        firsts.extend(found?);
    }
    let short = wanted.saturating_sub(in_window.len() + firsts.len());
    if short == 0 {
        return Ok(firsts);
    }
    let held = not_among(rows.iter().chain(&firsts));
    let more = src
        .rows(and(vec![goods, held]), Arc::clone(&key.order), 0, short)
        .await?;
    firsts.extend(more);
    Ok(firsts)
}

/// `seatOrder`: the order inside a shared seat, one turn per seller, a seller with a free plan first.
pub fn seat_order<R: SeatRow>(
    rows: Vec<R>,
    free_first: bool,
    merge_round_robin: impl FnOnce(Vec<Vec<R>>) -> Vec<R>,
) -> Vec<R> {
    // A price of `null` is not free.
    let free = |r: &R| free_first && r.price() == Some(0.0);
    let mut by_seller: IndexMap<String, Vec<R>> = IndexMap::new();
    for row in rows {
        let key = row.seller_id().unwrap_or_else(|| row.id()).to_owned();
        by_seller.entry(key).or_default().push(row);
    }
    let (mut with_free, mut rest) = (Vec::new(), Vec::new());
    for group in by_seller.into_values() {
        let (mut first, then): (Vec<R>, Vec<R>) = group.into_iter().partition(&free);
        let leads = !first.is_empty();
        first.extend(then);
        if leads {
            with_free.push(first);
        } else {
            rest.push(first);
        }
    }
    with_free.append(&mut rest);
    merge_round_robin(with_free)
}

/// Which part of a page the head serves, and where the tail starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PagePlan {
    /// `[start, end)` of the head.
    pub from_head: Option<(usize, usize)>,
    /// Counted from the end of the head.
    pub tail_skip: usize,
    pub tail_take: usize,
}

/// `feedPagePlan`.
#[must_use]
pub fn feed_page_plan(head_len: usize, offset: usize, limit: usize) -> PagePlan {
    if offset >= head_len {
        return PagePlan {
            from_head: None,
            tail_skip: offset - head_len,
            tail_take: limit,
        };
    }
    let end = offset.saturating_add(limit).min(head_len);
    PagePlan {
        from_head: Some((offset, end)),
        tail_skip: 0,
        tail_take: limit - (end - offset),
    }
}

/// `feedPageAfterHead`: one page at any offset, cut from a head the seat rules have dealt; the tail excludes the head.
///
/// # Errors
/// The scope or the tail's query failed.
pub async fn feed_page_after_head<S: FeedSource>(
    src: &S,
    head: &[S::Row],
    where_: ListingWhere,
    order: &[ListingOrder],
    offset: usize,
    limit: usize,
    teachers: bool,
) -> Result<Vec<S::Row>, S::Error> {
    let plan = feed_page_plan(head.len(), offset, limit);
    let mut page = plan
        .from_head
        .and_then(|(start, end)| head.get(start..end))
        .unwrap_or_default()
        .to_vec();
    if plan.tail_take == 0 {
        return Ok(page);
    }
    let scoped = src.scope(where_, teachers).await?;
    let where_ = and(vec![scoped, not_among(head)]);
    let tail = src
        .rows(where_, order.into(), plan.tail_skip, plan.tail_take)
        .await?;
    page.extend(tail);
    Ok(page)
}
