//! `src/app/api/listings/semantic-rank.ts`; unit `shared:app/api/listings#2`, note `shared-app_api_listings-2.md`.
//!
//! The Vertex ranking of a text query. The keyword path answers when Vertex is not configured, finds nothing or is slow.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use crate::feed_diversity::DEFAULT_FEED_SORT;
use crate::ranked_page::{PageArgs, PageSource, RANKED_SET_TTL, page_ranked_then_tail};
use crate::serialize::CardRow;
use eno_base::guides_registry::Lang;
use eno_base::listing_where::{Column, ListingOrder, ListingWhere, Scalar, Test};
use eno_base::ranking_formula::{relevance_from_position, search_score};
use eno_core::cx::Cx;
use eno_core::vertex_search::{
    SearchFilters, VertexCfg, vertex_configured, vertex_search_listing_ids,
};
use eno_db::{BoxFuture, DbTime, Window};
use futures_util::future::join;
use indexmap::IndexMap;
use js_compat::text::utf16_len;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::time::Instant;

/// Global daily ceiling on real Vertex calls; a cache hit is free.
pub const VERTEX_DAILY_BUDGET: i32 = 5000;
const RANK_CACHE_MAX: usize = 200;
const VERTEX_WAIT: Duration = Duration::from_millis(2500);
const TAKE: u32 = 120;

/// What [`ScoreRow`] reads, from `"Listing" l`.
pub const SCORE_COLUMNS: &str = r#"l.id, l."sellerTrustScore", l."postedAt""#;

#[derive(Clone, Debug, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct ScoreRow {
    pub id: String,
    pub seller_trust_score: i32,
    pub posted_at: DbTime,
}

/// The two reads of this path beside the page's. Neither is scoped here: the filters carry the scope already.
pub trait SemanticSource: PageSource {
    fn score_rows(&self, where_: ListingWhere)
    -> BoxFuture<'_, Result<Vec<ScoreRow>, Self::Error>>;
    fn count(&self, where_: ListingWhere) -> BoxFuture<'_, Result<i64, Self::Error>>;
}

/// Vertex and its budget.
pub trait Engine: Send + Sync + 'static {
    /// `vertexConfigured()`.
    fn configured(&self) -> bool;
    /// One call of today's budget. False also when the limiter cannot be reached.
    fn charge(&self) -> BoxFuture<'_, bool>;
    /// `vertexSearchListingIds(..).catch(() => null)`.
    fn search(
        &self,
        query: String,
        filters: SearchFilters,
    ) -> BoxFuture<'static, Option<Vec<String>>>;
}

/// The [`Engine`] of the running service.
#[derive(Clone)]
pub struct VertexEngine(pub Cx);

impl std::fmt::Debug for VertexEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VertexEngine")
    }
}

impl Engine for VertexEngine {
    fn configured(&self) -> bool {
        vertex_configured(&VertexCfg::new(&self.0.config))
    }

    fn charge(&self) -> BoxFuture<'_, bool> {
        Box::pin(async {
            self.0
                .db
                .rate_limit_strict(
                    "listings-vertex",
                    "global",
                    VERTEX_DAILY_BUDGET,
                    Window::days(1),
                )
                .await
                .success
        })
    }

    fn search(
        &self,
        query: String,
        filters: SearchFilters,
    ) -> BoxFuture<'static, Option<Vec<String>>> {
        let cx = self.0.clone();
        Box::pin(async move {
            vertex_search_listing_ids(&cx, &query, &filters)
                .await
                .ok()
                .flatten()
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SemanticArgs<'a> {
    pub q: Option<&'a str>,
    pub loose_match: bool,
    pub featured_only: bool,
    pub sort: &'a str,
    pub category: Option<&'a str>,
    /// None where TypeScript has NaN.
    pub price_min: Option<f64>,
    pub price_max: Option<f64>,
    pub offset: i64,
    pub limit: i64,
    /// `andFilters` without `pgTextFilter`.
    pub structural: &'a [ListingWhere],
    /// `andFilters`.
    pub and_filters: &'a [ListingWhere],
    pub order_by: &'a [ListingOrder],
    pub teachers: bool,
    /// The app gate `app-ai-notice`: the words must not go to Google.
    pub no_ai: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SemanticAnswer {
    /// None: the keyword path answers.
    pub listings: Option<Vec<CardRow>>,
    pub total: i64,
    /// This answer differs from a browser's and must not be kept by the edge.
    pub ai_skipped: bool,
}

/// `JSON.stringify({ q, catArg, minP, maxP })`.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    q: String,
    category: Option<String>,
    min: Option<u64>,
    max: Option<u64>,
}

/// JSON writes `null` for NaN and for an infinity, and `0` for `-0`.
fn json_number(n: Option<f64>) -> Option<u64> {
    n.filter(|n| n.is_finite()).map(|n| (n + 0.0).to_bits())
}

/// In the order of insertion: the first is evicted.
type Cache = IndexMap<Key, (Instant, Vec<String>)>;

/// The semantic ranker and its cache of paid answers. The server keeps one.
pub struct SemanticRanker<S: SemanticSource, E: Engine> {
    source: Arc<S>,
    engine: E,
    cache: Mutex<Cache>,
}

impl<S: SemanticSource, E: Engine> std::fmt::Debug for SemanticRanker<S, E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SemanticRanker")
    }
}

impl<S: SemanticSource, E: Engine> SemanticRanker<S, E> {
    #[must_use]
    pub fn new(source: Arc<S>, engine: E) -> Self {
        Self {
            source,
            engine,
            cache: Mutex::default(),
        }
    }

    /// The ids Vertex ranked for these words, from the cache or a paid call. A miss is remembered as no ids, a refused budget is not.
    async fn ids(&self, q: &str, a: &SemanticArgs<'_>) -> Vec<String> {
        let category = a.category.filter(|c| !c.is_empty() && *c != "all");
        let price = |p: Option<f64>| p.filter(|p| !p.is_nan());
        let (min, max) = (price(a.price_min), price(a.price_max));
        let key = Key {
            q: q.to_owned(),
            category: category.map(str::to_owned),
            min: json_number(min),
            max: json_number(max),
        };
        let lock = || self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, ids)) = lock().get(&key)
            && at.elapsed() < RANKED_SET_TTL
        {
            return ids.clone();
        }
        if !self.engine.charge().await {
            return Vec::new();
        }
        let filters = SearchFilters {
            category_slug: category.map(str::to_owned),
            min_price_vnd: min,
            max_price_vnd: max,
            take: Some(TAKE),
            lang: Lang::En,
        };
        // A task: a call that loses the race goes on, as the promise does.
        let call = tokio::spawn(self.engine.search(q.to_owned(), filters));
        let ids = tokio::time::timeout(VERTEX_WAIT, call)
            .await
            .ok()
            .and_then(Result::ok)
            .flatten()
            .unwrap_or_default();
        let mut cache = lock();
        if cache.len() >= RANK_CACHE_MAX {
            cache.shift_remove_index(0);
        }
        cache.insert(key, (Instant::now(), ids.clone()));
        ids
    }

    /// `semanticRank`.
    ///
    /// # Errors
    /// The scope or a read failed. There is no fallback here.
    pub async fn semantic_rank(&self, a: SemanticArgs<'_>) -> Result<SemanticAnswer, S::Error> {
        let Some(q) = a.q.filter(|q| utf16_len(q) >= 3) else {
            return Ok(SemanticAnswer::default());
        };
        if a.loose_match
            || a.featured_only
            || a.sort != DEFAULT_FEED_SORT
            || !self.engine.configured()
        {
            return Ok(SemanticAnswer::default());
        }
        if a.no_ai {
            return Ok(SemanticAnswer {
                ai_skipped: true,
                ..SemanticAnswer::default()
            });
        }
        let ids = self.ids(q, &a).await;
        if ids.is_empty() {
            return Ok(SemanticAnswer::default());
        }

        let scalars = |ids: &[String]| ids.iter().map(|id| Scalar::Text(id.clone())).collect();
        let mut where_ = a.structural.to_vec();
        where_.push(ListingWhere::Is(Column::Id, Test::In(scalars(&ids))));
        let rows = self.source.score_rows(ListingWhere::And(where_)).await?;
        let by_id: HashMap<&str, &ScoreRow> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
        let now = DbTime::now().millis();
        // Vertex's order, the rows the filters dropped left out; the position counts what is left.
        let mut ranked: Vec<(f64, &str)> = ids
            .iter()
            .filter_map(|id| by_id.get(id.as_str()))
            .enumerate()
            .map(|(i, r)| {
                let position = u32::try_from(i).unwrap_or(u32::MAX);
                let score = search_score(
                    relevance_from_position(f64::from(position)),
                    f64::from(r.seller_trust_score),
                    r.posted_at.millis(),
                    now,
                );
                (score, r.id.as_str())
            })
            .collect();
        ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal));
        let ranked_ids: Vec<String> = ranked.iter().map(|r| r.1.to_owned()).collect();

        let mut not_ranked = a.and_filters.to_vec();
        not_ranked.push(ListingWhere::Is(
            Column::Id,
            Test::NotIn(scalars(&ranked_ids)),
        ));
        let structural = ListingWhere::And(a.structural.to_vec());
        let all = ListingWhere::And(a.and_filters.to_vec());
        let page = PageArgs {
            ranked_ids: &ranked_ids,
            page_where: Some(&structural),
            tail_where: &all,
            order_by: a.order_by,
            offset: a.offset,
            limit: a.limit,
            teachers: a.teachers,
        };
        let (tail_total, page) = join(
            self.source.count(ListingWhere::And(not_ranked)),
            page_ranked_then_tail(&*self.source, page),
        )
        .await;
        let (tail_total, page) = (tail_total?, page?);
        let r = i64::try_from(ranked_ids.len()).unwrap_or(i64::MAX);
        Ok(SemanticAnswer {
            listings: Some(page),
            total: r.saturating_add(tail_total),
            ai_skipped: false,
        })
    }
}

#[cfg(test)]
mod tests;
