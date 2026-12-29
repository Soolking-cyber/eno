//! `src/app/api/listings/keyword-rank.ts`; unit `shared:app/api/listings#2`, note `shared-app_api_listings-2.md`.
//!
//! The order of a text search on the default sort: relevance instead of the browse blend. The row set is the feed's, only the order changes.
//! Others also import `RANK_SELECT` ([`RANK_COLUMNS`] from [`RANK_FROM`]), [`rank_candidates`] and [`relevance_order`].

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use crate::feed_diversity::{DEFAULT_FEED_SORT, Diversifiable, SeatOptions, diversify_by_seller};
use crate::question::Mark;
use crate::ranked_page::{PageArgs, PageSource, RANKED_SET_TTL, page_ranked_then_tail};
use crate::serialize::CardRow;
use eno_base::fold::fold;
use eno_base::listing_where::{Column, ListingOrder, ListingWhere, OrderColumn, Scalar, Test};
use eno_base::ranking_formula::search_score;
use eno_base::text_relevance::{
    CategoryRef, MatchClass, ParsedQuery, RelevanceRow, parse_search_query, query_model_context,
    row_extra_qualifier, score_row, subcategory_intent,
};
use eno_db::{BoxFuture, DbTime, float15};
use futures_util::future::{FutureExt, Shared, join};
use indexmap::IndexMap;
use js_compat::text::is_space;
use sqlx::{FromRow, Row, postgres::PgRow};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use tokio::time::Instant;

/// Pool A, by `rankScore`.
pub const POOL_A: usize = 600;
/// Pool B, the title hits.
pub const POOL_B: usize = 300;
const RANK_CACHE_MAX: usize = 200;

/// `rankScore DESC, id DESC`.
pub const RANK_ORDER: [ListingOrder; 2] = [
    ListingOrder {
        column: OrderColumn::RankScore,
        descending: true,
    },
    ListingOrder {
        column: OrderColumn::Id,
        descending: true,
    },
];

/// `RANK_SELECT`: what [`RankRow`] reads, from [`RANK_FROM`].
pub const RANK_COLUMNS: &str = r#"l.id, l."sellerId", l.title, l."titleVi", l.model, l."brandSlug", l."subcategorySlug", l."sellerTrustScore",
 l."postedAt", l."rankScore", c.slug AS "category.slug", c.name AS "category.name", c."nameVi" AS "category.nameVi""#;

pub const RANK_FROM: &str = r#""Listing" l JOIN "Category" c ON c.id = l."categoryId""#;

#[derive(Clone, Debug)]
pub struct RankRow {
    pub id: String,
    pub seller_id: String,
    pub text: RelevanceRow,
    pub seller_trust_score: i32,
    pub posted_at: DbTime,
    pub rank_score: f64,
}

impl FromRow<'_, PgRow> for RankRow {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            seller_id: row.try_get("sellerId")?,
            text: RelevanceRow {
                title: row.try_get("title")?,
                title_vi: row.try_get("titleVi")?,
                model: row.try_get("model")?,
                brand_slug: row.try_get("brandSlug")?,
                subcategory_slug: row.try_get("subcategorySlug")?,
                category: CategoryRef {
                    slug: row.try_get("category.slug")?,
                    name: row.try_get("category.name")?,
                    name_vi: row.try_get("category.nameVi")?,
                },
            },
            seller_trust_score: row.try_get("sellerTrustScore")?,
            posted_at: row.try_get("postedAt")?,
            rank_score: float15(row.try_get("rankScore")?),
        })
    }
}

/// A candidate the ranker can order. The typeahead passes wider rows.
pub trait Rankable {
    fn id(&self) -> &str;
    fn seller_id(&self) -> &str;
    fn relevance(&self) -> &RelevanceRow;
    fn trust(&self) -> i32;
    fn posted_at_ms(&self) -> i64;
    fn rank_score(&self) -> f64;
}

impl Rankable for RankRow {
    fn id(&self) -> &str {
        &self.id
    }
    fn seller_id(&self) -> &str {
        &self.seller_id
    }
    fn relevance(&self) -> &RelevanceRow {
        &self.text
    }
    fn trust(&self) -> i32 {
        self.seller_trust_score
    }
    fn posted_at_ms(&self) -> i64 {
        self.posted_at.millis()
    }
    fn rank_score(&self) -> f64 {
        self.rank_score
    }
}

/// The candidate read.
pub trait RankSource: PageSource {
    type Rank: Rankable + Clone + Send + Sync + 'static;

    /// `findMany({ where, orderBy, take, select })`.
    fn rank_rows<'a>(
        &'a self,
        where_: ListingWhere,
        order: &'a [ListingOrder],
        take: usize,
    ) -> BoxFuture<'a, Result<Vec<Self::Rank>, Self::Error>>;

    /// The first `take_a` rows of `scoped`, and the first `take_b` of those that `strong` holds for as well, both by [`RANK_ORDER`].
    fn rank_pools<'a>(
        &'a self,
        scoped: &'a ListingWhere,
        strong: Option<ListingWhere>,
        take_a: usize,
        take_b: usize,
    ) -> Pools<'a, Self::Rank, Self::Error> {
        Box::pin(async move {
            let pool_b = async {
                match strong {
                    Some(strong) => {
                        let both = ListingWhere::And(vec![scoped.clone(), strong]);
                        self.rank_rows(both, &RANK_ORDER, take_b).await
                    }
                    None => Ok(Vec::new()),
                }
            };
            // Both run to their end, as with `Promise.all`: a read dropped half way would cost its connection.
            let (a, b) = join(self.rank_rows(scoped.clone(), &RANK_ORDER, take_a), pool_b).await;
            Ok((a?, b?))
        })
    }
}

/// Pool A and pool B.
pub type Pools<'a, R, E> = BoxFuture<'a, Result<(Vec<R>, Vec<R>), E>>;

/// `String.prototype.replace(/\s+/g, '-')`.
fn hyphenated(term: &str) -> String {
    let mut out = String::with_capacity(term.len());
    let mut in_space = false;
    for c in term.chars() {
        if is_space(c) {
            if !in_space {
                out.push('-');
            }
        } else {
            out.push(c);
        }
        in_space = is_space(c);
    }
    out
}

fn contains(column: Column, text: &str) -> ListingWhere {
    ListingWhere::Is(
        column,
        Test::Contains {
            text: text.to_owned(),
            any_case: true,
        },
    )
}

/// The title-hit clause of pool B: every unit, by any of its terms, in the title, the model, the brand or the aisle the term names.
#[must_use]
pub fn strong_sql(q: &ParsedQuery) -> ListingWhere {
    let units = q.units.iter().enumerate().map(|(i, u)| {
        let mut or = Vec::new();
        for t in &u.terms {
            or.push(contains(Column::Title, t));
            or.push(contains(Column::TitleVi, t));
            or.push(contains(Column::Model, t));
            or.push(ListingWhere::Is(
                Column::BrandSlug,
                Test::StartsWith {
                    text: hyphenated(t),
                    any_case: false,
                },
            ));
            let aisles = subcategory_intent(t);
            if !aisles.is_empty() {
                let slugs = aisles.iter().map(|s| Scalar::Text((*s).to_owned()));
                or.push(ListingWhere::Is(
                    Column::SubcategorySlug,
                    Test::In(slugs.collect()),
                ));
            }
        }
        // The Vietnamese title as typed too: ILIKE cannot fold accents.
        if let Some(typed) = q.typed.get(i)
            && !typed.is_empty()
            && u.terms.first() != Some(typed)
        {
            or.push(contains(Column::TitleVi, typed));
        }
        ListingWhere::Or(or)
    });
    ListingWhere::And(units.collect())
}

/// Both candidate pools of an already scoped `where`, merged by id, pool A's order first.
///
/// # Errors
/// A read failed.
pub async fn rank_candidates<S: RankSource>(
    src: &S,
    scoped: &ListingWhere,
    q: &ParsedQuery,
    take_a: usize,
    take_b: usize,
) -> Result<Vec<S::Rank>, S::Error> {
    let strong = (!q.units.is_empty()).then(|| strong_sql(q));
    let (a, b) = src.rank_pools(scoped, strong, take_a, take_b).await?;
    let mut seen = HashSet::new();
    Ok(a.into_iter()
        .chain(b)
        .filter(|r| seen.insert(r.id().to_owned()))
        .collect())
}

#[derive(Clone, Debug)]
pub struct Ordered<R> {
    /// Every unit found in the row's own words: the `title` tier first.
    pub strong: Vec<R>,
    pub weak: Vec<R>,
    pub title_count: usize,
}

/// `b - a` of two numbers as a sort reads it: the larger first. A NaN, which the column never holds, sorts as a number of its own.
fn larger_first(a: f64, b: f64) -> Ordering {
    if a == b {
        Ordering::Equal
    } else {
        b.partial_cmp(&a).unwrap_or_else(|| b.total_cmp(&a))
    }
}

fn by_rank_desc<R: Rankable>(a: &R, b: &R) -> Ordering {
    larger_first(a.rank_score(), b.rank_score()).then_with(|| b.id().cmp(a.id()))
}

/// One row of a tie run, seated by seller and model.
struct Tied<R> {
    seat: String,
    row: R,
}

impl<R: Rankable> Diversifiable for Tied<R> {
    fn id(&self) -> &str {
        self.row.id()
    }
    fn seller_id(&self) -> Option<&str> {
        Some(&self.seat)
    }
    fn subcategory_slug(&self) -> Option<&str> {
        None
    }
    fn listing_type(&self) -> Option<&str> {
        None
    }
    fn condition(&self) -> Option<&str> {
        None
    }
    fn category_slug(&self) -> Option<&str> {
        None
    }
}

/// `<sellerId>|<model, else the title's first three words>`.
fn seat<R: Rankable>(row: &R) -> String {
    let text = row.relevance();
    let mut product = fold(text.model.as_deref().unwrap_or(""));
    if product.is_empty() {
        // A folded text has single spaces and none at its ends.
        product = fold(&text.title)
            .split(' ')
            .take(3)
            .collect::<Vec<_>>()
            .join(" ");
    }
    format!("{}|{product}", row.seller_id())
}

struct Scored<R> {
    row: R,
    s: f64,
    tier: u8,
}

/// The candidates in relevance order. Pure given `now_ms`.
#[must_use]
pub fn relevance_order<R: Rankable + Clone>(
    rows: &[R],
    q: &ParsedQuery,
    now_ms: i64,
) -> Ordered<R> {
    let mut strong = Vec::new();
    let mut weak = Vec::new();
    let model = query_model_context(q);
    for r in rows {
        let text = r.relevance();
        let score = score_row(text, q);
        if !score.strong {
            weak.push(r.clone());
            continue;
        }
        // Four tiers: `title` before `aside`, and in each the exact model before one with a qualifier the query lacks.
        let tier = if score.match_class == MatchClass::Title {
            0
        } else {
            2
        } + u8::from(row_extra_qualifier(
            &text.title,
            text.title_vi.as_deref(),
            &model,
        ));
        strong.push(Scored {
            row: r.clone(),
            s: search_score(
                score.relevance,
                f64::from(r.trust()),
                r.posted_at_ms(),
                now_ms,
            ),
            tier,
        });
    }
    strong.sort_by(|a, b| {
        a.tier
            .cmp(&b.tier)
            .then_with(|| larger_first(a.s, b.s))
            .then_with(|| by_rank_desc(&a.row, &b.row))
    });
    let title_count = strong.iter().filter(|x| x.tier <= 1).count();

    // Exact ties only (one tier, one score to the thousandth) are dealt out by seller and model.
    let thousandth = |s: f64| js_compat::number::round(s * 1000.0);
    let mut out = Vec::with_capacity(strong.len());
    let mut rest = strong.into_iter().peekable();
    while let Some(first) = rest.next() {
        let (tier, key) = (first.tier, thousandth(first.s));
        let mut run = vec![first.row];
        while let Some(next) = rest.next_if(|x| x.tier == tier && thousandth(x.s) == key) {
            run.push(next.row);
        }
        if run.len() < 3 {
            out.append(&mut run);
        } else {
            let tied = run
                .into_iter()
                .map(|row| Tied {
                    seat: seat(&row),
                    row,
                })
                .collect();
            let dealt = diversify_by_seller(tied, SeatOptions::default());
            out.extend(dealt.into_iter().map(|t| t.row));
        }
    }
    weak.sort_by(by_rank_desc);
    Ordered {
        strong: out,
        weak,
        title_count,
    }
}

/// The strong ids of one (scoped where, query). The first `title_count` are the `title` tier.
struct RankedSet {
    ids: Vec<String>,
    title_count: usize,
}

type Key = (ListingWhere, String);
type Work<E> = Shared<BoxFuture<'static, Result<Arc<RankedSet>, Option<Arc<E>>>>>;

struct Memo<E> {
    /// In the order of the last use: the first is evicted.
    cache: IndexMap<Mark, (Instant, Arc<RankedSet>)>,
    in_flight: HashMap<Mark, Work<E>>,
}

/// Takes a computation off the list however it ends.
struct Landing<E> {
    memo: Arc<Mutex<Memo<E>>>,
    key: Mark,
}

impl<E> Drop for Landing<E> {
    fn drop(&mut self) {
        self.memo
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .in_flight
            .remove(&self.key);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct KeywordArgs<'a> {
    pub q: Option<&'a str>,
    pub loose_match: bool,
    pub featured_only: bool,
    pub sort: &'a str,
    pub offset: i64,
    pub limit: i64,
    /// The feed's filter, not yet scoped.
    pub where_: &'a ListingWhere,
    pub order_by: &'a [ListingOrder],
    /// The teacher decision `where_` carries (`teachersIn`).
    pub teachers: bool,
}

#[derive(Clone, Debug, Default)]
pub struct KeywordAnswer {
    /// None: this path does not apply or failed, the caller serves the feed as before.
    pub listings: Option<Vec<CardRow>>,
    /// None: no `matchClass` in the answer.
    pub title_ids: Option<HashSet<String>>,
}

impl KeywordAnswer {
    /// `matchClassOf`. `Aside` also for the weak rows and every row past the candidate pools.
    #[must_use]
    pub fn match_class_of(&self, id: &str) -> Option<MatchClass> {
        self.title_ids.as_ref().map(|titles| {
            if titles.contains(id) {
                MatchClass::Title
            } else {
                MatchClass::Aside
            }
        })
    }
}

/// The keyword ranker and its memo of ranked ids. The server keeps one.
pub struct KeywordRanker<S: RankSource> {
    source: Arc<S>,
    memo: Arc<Mutex<Memo<S::Error>>>,
}

impl<S: RankSource> std::fmt::Debug for KeywordRanker<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeywordRanker")
    }
}

impl<S: RankSource> KeywordRanker<S> {
    #[must_use]
    pub fn new(source: Arc<S>) -> Self {
        Self {
            source,
            memo: Arc::new(Mutex::new(Memo {
                cache: IndexMap::new(),
                in_flight: HashMap::new(),
            })),
        }
    }

    /// `keywordRank`. It does not fail: a failed ranking is logged and answered with nothing.
    pub async fn keyword_rank(&self, a: KeywordArgs<'_>) -> KeywordAnswer {
        let Some(q) = a.q.filter(|q| !q.is_empty()) else {
            return KeywordAnswer::default();
        };
        if a.loose_match || a.featured_only || a.sort != DEFAULT_FEED_SORT {
            return KeywordAnswer::default();
        }
        let query = parse_search_query(q);
        if query.units.is_empty() {
            return KeywordAnswer::default();
        }
        match self.ranked_page(q, query, a).await {
            Ok(answer) => answer,
            Err(error) => {
                let error = error.map_or_else(
                    || "the ranking task ended without an answer".to_owned(),
                    |e| e.to_string(),
                );
                tracing::error!(%error, "[keyword-rank] ranking failed — serving the unranked feed order");
                KeywordAnswer::default()
            }
        }
    }

    async fn ranked_page(
        &self,
        q: &str,
        query: ParsedQuery,
        a: KeywordArgs<'_>,
    ) -> Result<KeywordAnswer, Option<Arc<S::Error>>> {
        let shared = |e| Some(Arc::new(e));
        let scoped = self
            .source
            .scope(a.where_.clone(), a.teachers)
            .await
            .map_err(shared)?;
        let set = self.ranked_ids((scoped, q.to_owned()), query).await?;
        let titles = set.ids.iter().take(set.title_count).cloned().collect();
        let page = PageArgs {
            ranked_ids: &set.ids,
            page_where: Some(a.where_),
            tail_where: a.where_,
            order_by: a.order_by,
            offset: a.offset,
            limit: a.limit,
            teachers: a.teachers,
        };
        let listings = page_ranked_then_tail(&*self.source, page)
            .await
            .map_err(shared)?;
        Ok(KeywordAnswer {
            listings: Some(listings),
            title_ids: Some(titles),
        })
    }

    /// One computation for concurrent identical searches. It runs as a task: a reader who leaves does not stop it.
    async fn ranked_ids(
        &self,
        key: Key,
        query: ParsedQuery,
    ) -> Result<Arc<RankedSet>, Option<Arc<S::Error>>> {
        let mark = Mark::of(&key);
        let work = {
            let mut memo = self.memo.lock().unwrap_or_else(PoisonError::into_inner);
            let fresh = memo
                .cache
                .get(&mark)
                .is_some_and(|(at, _)| at.elapsed() < RANKED_SET_TTL);
            if fresh && let Some(hit) = memo.cache.shift_remove(&mark) {
                let set = hit.1.clone();
                memo.cache.insert(mark, hit);
                return Ok(set);
            }
            if let Some(running) = memo.in_flight.get(&mark) {
                running.clone()
            } else {
                let work = self.start(mark, key.0, query);
                // The task takes the key off again under this lock, so not before it is in.
                memo.in_flight.insert(mark, work.clone());
                work
            }
        };
        work.await
    }

    fn start(&self, key: Mark, scoped: ListingWhere, query: ParsedQuery) -> Work<S::Error> {
        let source = self.source.clone();
        let memo = self.memo.clone();
        let task = tokio::spawn(async move {
            let landing = Landing { memo, key };
            let rows = rank_candidates(&*source, &scoped, &query, POOL_A, POOL_B)
                .await
                .map_err(|e| Some(Arc::new(e)))?;
            let order = relevance_order(&rows, &query, DbTime::now().millis());
            let set = Arc::new(RankedSet {
                ids: order.strong.iter().map(|r| r.id().to_owned()).collect(),
                title_count: order.title_count,
            });
            let mut memo = landing.memo.lock().unwrap_or_else(PoisonError::into_inner);
            memo.cache.shift_remove(&landing.key);
            memo.cache
                .retain(|_, (at, _)| at.elapsed() < RANKED_SET_TTL);
            if memo.cache.len() >= RANK_CACHE_MAX {
                memo.cache.shift_remove_index(0);
            }
            memo.cache
                .insert(landing.key, (Instant::now(), set.clone()));
            drop(memo);
            Ok(set)
        });
        async move { task.await.unwrap_or(Err(None)) }
            .boxed()
            .shared()
    }
}

#[cfg(test)]
mod tests;
