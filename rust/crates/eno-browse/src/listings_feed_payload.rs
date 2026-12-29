//! `src/app/api/listings/feed-payload.ts`; unit `shared:app/api/listings#1`, note `shared-app_api_listings-1.md`.
//!
//! The browse and search feed for one address, or with `histogram=1` its prices. The feed's route, the MCP server's search and the voice
//! guide all answer from here, so that they tell the same numbers. The server keeps one [`FeedPayloads`].

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;
use std::sync::Arc;

use eno_ads::serve::{AdPick, AdServe, HasId, PickOpts, ad_eligible_request, with_ad};
use eno_ai::translate::localize_listing_titles;
use eno_base::job_pay_param::JOBS_CATEGORY_SLUG;
use eno_base::listing_where::ListingWhere;
use eno_base::province_match::PROVINCE_NAMES_EN;
use eno_base::text_relevance::MatchClass;
use eno_base::types::SerializedListingCard;
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::RequestMemo;
use eno_db::{BoxFuture, DbError, DbTime, sqlx};
use eno_listings::facet_counts::{
    FacetCountOptions, FacetCounts, FacetMemory, ReleaseKey, compute_facet_counts, released_params,
    subcategory_dimension, subcategory_drop_plan,
};
use eno_listings::feed_diversity::{diversity_applies_to, goods_seats_for, shared_seats_for};
use eno_listings::feed_query::{
    FeedFilters, FeedOptions, ListingDb, RequestFeeds, in_app_only, intent_word,
};
use eno_listings::feed_window::{FeedOpts, FeedWindow, feed_page_after_head};
use eno_listings::keyword_rank::{KeywordArgs, KeywordRanker};
use eno_listings::price_histogram::{PriceHistogram, build_histogram};
use eno_listings::ranked_page::PageSource;
use eno_listings::related_rail::{
    AnswerRow, RELATED_DEADLINE, RailSource, RelatedRail, related_rail, wants_related_rail,
    within_deadline,
};
use eno_listings::semantic_rank::{Engine, SemanticArgs, SemanticRanker, VertexEngine};
use eno_listings::serialize::{CardRow, serialize_listing_card};
use eno_listings::trending_rail::{TRENDING_ORDER, pick_rail_ids};
use indexmap::IndexMap;
use js_compat::json::as_javascript;
use js_compat::url::Query;
use serde::{Serialize, Serializer, ser::Error as _};
use serde_json::Value;

pub use eno_listings::feed_query::{Clause, FeedError, Feeds, Tag, feed_order_by};

#[cfg(test)]
#[path = "listings_feed_payload_tests.rs"]
mod tests;

/// What two other units give the feed.
pub trait Neighbours: Send + Sync + 'static {
    /// `pickRailIds(scoped, TRENDING_ORDER, { pool, take, excludeIds })` of `core/trending-rail.ts` (unit `shared:lib/core#6`).
    fn rail_ids<'a>(
        &'a self,
        scoped: ListingWhere,
        pool: i64,
        take: usize,
        exclude: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>>;

    /// `pickAd(feedWhere, lang, now, { creatives, preview })` of `ads/serve.ts` (unit `shared:lib/ads#4`). A failure of it is no ad.
    fn pick_ad<'a>(
        &'a self,
        feed: &'a ListingWhere,
        lang: Option<&'a str>,
        now: DbTime,
        creatives: bool,
        preview: bool,
    ) -> BoxFuture<'a, AdPick>;
}

/// The public feed's own.
struct Real {
    cx: Cx,
    ads: Arc<AdServe>,
}

impl Neighbours for Real {
    fn rail_ids<'a>(
        &'a self,
        scoped: ListingWhere,
        pool: i64,
        take: usize,
        exclude: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>> {
        Box::pin(async move {
            let pool = usize::try_from(pool).unwrap_or(0);
            let ids = pick_rail_ids(
                &self.cx,
                &scoped,
                &TRENDING_ORDER,
                pool,
                take,
                Some(exclude),
            );
            ids.await.map_err(|error| match error {
                Error::Db(error) => error.into(),
                other => DbError::from(sqlx::Error::Protocol(other.to_string())).into(),
            })
        })
    }

    fn pick_ad<'a>(
        &'a self,
        feed: &'a ListingWhere,
        lang: Option<&'a str>,
        now: DbTime,
        creatives: bool,
        preview: bool,
    ) -> BoxFuture<'a, AdPick> {
        let o = PickOpts { creatives, preview };
        Box::pin(self.ads.pick_ad(feed, lang, now, o))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PayloadOptions {
    /// The words must not go to Google: an app's request under its gate.
    pub no_ai: bool,
    /// Paid ads: the public route only.
    pub ads: bool,
    /// No listing that pays eno a commission: the MCP server's search only.
    pub no_commission: bool,
}

/// One entry of `listings`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum FeedCard {
    Listing(Box<SerializedListingCard>),
    /// The paid one, as the ads give it: a listing's card with `isSponsored` and `adId`.
    Ad(Value),
}

impl FeedCard {
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Listing(card) => &card.id,
            Self::Ad(card) => card["id"].as_str().unwrap_or_default(),
        }
    }
}

impl HasId for FeedCard {
    fn id(&self) -> &str {
        Self::id(self)
    }
}

/// The answer, in the order its keys are sent.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedPage {
    /// The page, and before it the paid listing when there is one: then it can hold one more than `limit`.
    pub listings: Vec<FeedCard>,
    pub total: i64,
    pub offset: i64,
    pub limit: i64,
    /// Sent on every page; empty without a category.
    #[serde(serialize_with = "as_object")]
    pub subcategory_counts: IndexMap<String, i64>,
    pub category_total: i64,
    /// `{}` past the first page and with `facets=0`.
    pub facets: FacetCounts,
    /// The district that was read out of the words and applied. The chip of the page shows this.
    pub inferred_district: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related: Option<RelatedRail>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ad_creative: Option<Value>,
}

/// Whole-number keys first, as JavaScript writes them.
fn as_object<S: Serializer>(counts: &IndexMap<String, i64>, s: S) -> Result<S::Ok, S::Error> {
    let counts = serde_json::to_value(counts).map_err(S::Error::custom)?;
    as_javascript(counts).serialize(s)
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum FeedBody {
    Histogram(PriceHistogram),
    Feed(Box<FeedPage>),
}

impl FeedBody {
    #[must_use]
    pub fn total(&self) -> i64 {
        match self {
            Self::Histogram(prices) => prices.total,
            Self::Feed(page) => page.total,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FeedPayload {
    pub body: FeedBody,
    pub cache_control: &'static str,
}

const HISTOGRAM_KEPT: &str = "public, max-age=30, s-maxage=120, stale-while-revalidate=300";
const FEED_KEPT: &str = "public, max-age=15, s-maxage=60, stale-while-revalidate=300";
/// ⛔ An ad that eno removes must be gone within a minute, so no stale time.
const CREATIVE_KEPT: &str = "public, max-age=15, s-maxage=45";
/// ⛔ The edge knows only the address: an app's answer without the ranking, or the test of the ads, must not become everybody's.
const NOT_KEPT: &str = "private, no-store";

/// The reads of the rail.
struct Rail {
    listings: ListingDb,
    neighbours: Arc<dyn Neighbours>,
}

impl RailSource for Rail {
    type Error = FeedError;

    fn scope(&self, where_: ListingWhere) -> BoxFuture<'_, Result<ListingWhere, FeedError>> {
        PageSource::scope(&self.listings, where_, false)
    }

    fn pick<'a>(
        &'a self,
        scoped: ListingWhere,
        pool: i64,
        take: usize,
        exclude: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>> {
        self.neighbours.rail_ids(scoped, pool, take, exclude)
    }

    fn cards(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Vec<CardRow>, FeedError>> {
        PageSource::cards(&self.listings, where_)
    }
}

struct Inner<E: Engine> {
    feeds: Feeds,
    listings: Arc<ListingDb>,
    window: FeedWindow<ListingDb>,
    keywords: KeywordRanker<ListingDb>,
    semantic: SemanticRanker<ListingDb, E>,
    facets: FacetMemory,
    neighbours: Arc<dyn Neighbours>,
}

/// `buildFeedPayload` and everything the process remembers for it.
pub struct FeedPayloads<E: Engine = VertexEngine>(Arc<Inner<E>>);

impl<E: Engine> Clone for FeedPayloads<E> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<E: Engine> fmt::Debug for FeedPayloads<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FeedPayloads")
    }
}

/// The feed of a surface without ads: the rail alone.
struct NoAds(Cx);

impl Neighbours for NoAds {
    fn rail_ids<'a>(
        &'a self,
        scoped: ListingWhere,
        pool: i64,
        take: usize,
        exclude: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>> {
        Box::pin(async move {
            let pool = usize::try_from(pool).unwrap_or(0);
            let picked =
                pick_rail_ids(&self.0, &scoped, &TRENDING_ORDER, pool, take, Some(exclude));
            picked.await.map_err(|error| match error {
                Error::Db(error) => error.into(),
                error => {
                    tracing::error!(%error, "the rail was not chosen");
                    FeedError::Stopped
                }
            })
        })
    }

    fn pick_ad<'a>(
        &'a self,
        _: &'a ListingWhere,
        _: Option<&'a str>,
        _: DbTime,
        _: bool,
        _: bool,
    ) -> BoxFuture<'a, AdPick> {
        Box::pin(async {
            AdPick {
                listing: None,
                creative: None,
            }
        })
    }
}

impl FeedPayloads {
    /// The public feed, with its rail and its ads. ⛔ `ads`: the process's one.
    #[must_use]
    pub fn public(cx: &Cx, feeds: Feeds, ads: Arc<AdServe>) -> Self {
        let cx = cx.clone();
        Self::new(
            &cx,
            feeds,
            Arc::new(Real {
                cx: cx.clone(),
                ads,
            }),
        )
    }

    /// For a caller that never asks for ads ([`PayloadOptions::ads`]).
    #[must_use]
    pub fn without_ads(cx: &Cx, feeds: Feeds) -> Self {
        Self::new(cx, feeds, Arc::new(NoAds(cx.clone())))
    }

    #[must_use]
    pub fn new(cx: &Cx, feeds: Feeds, neighbours: Arc<dyn Neighbours>) -> Self {
        Self::with_engine(feeds, neighbours, VertexEngine(cx.clone()))
    }
}

/// The rows of a page before they are cards.
struct Rows {
    rows: Vec<CardRow>,
    /// Of each row, when the ranker of the words answered.
    classes: Option<Vec<Option<MatchClass>>>,
}

impl From<Vec<CardRow>> for Rows {
    fn from(rows: Vec<CardRow>) -> Self {
        Self {
            rows,
            classes: None,
        }
    }
}

/// The subcategories whose taps drop the same filters, and the filter their counts are over.
struct SubPlan {
    targets: Vec<String>,
    base: Vec<ListingWhere>,
}

fn given(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.is_empty())
}

impl<E: Engine> FeedPayloads<E> {
    #[must_use]
    pub fn with_engine(feeds: Feeds, neighbours: Arc<dyn Neighbours>, engine: E) -> Self {
        let listings = Arc::new(feeds.listings().clone());
        Self(Arc::new(Inner {
            window: FeedWindow::new(Arc::clone(&listings)),
            keywords: KeywordRanker::new(Arc::clone(&listings)),
            semantic: SemanticRanker::new(Arc::clone(&listings), engine),
            facets: FacetMemory::new(),
            listings,
            feeds,
            neighbours,
        }))
    }

    #[must_use]
    pub fn feeds(&self) -> &Feeds {
        &self.0.feeds
    }

    /// `buildFeedPayload`. `memo` is the request's.
    ///
    /// # Errors
    /// Any read of the answer failed. Only the counts of the chips, the related rail and the ads may fail and leave the answer whole, but for
    /// the desk: without the edition's scope there is no answer.
    pub async fn build_feed_payload(
        &self,
        memo: &RequestMemo,
        p: &Query,
        o: PayloadOptions,
    ) -> Result<FeedPayload, FeedError> {
        self.payload_at(memo, p, o, DbTime::now()).await
    }

    async fn payload_at(
        &self,
        memo: &RequestMemo,
        p: &Query,
        o: PayloadOptions,
        now: DbTime,
    ) -> Result<FeedPayload, FeedError> {
        let me = &*self.0;
        let resolved = me
            .feeds
            .resolve_feed_filters(Some(memo), p, now, o.no_commission);
        let mut f = resolved.await?;
        f.suit_words(&me.listings.db).await;
        if f.histogram {
            let prices = me.listings.prices(&f.all()).await?;
            return Ok(FeedPayload {
                body: FeedBody::Histogram(build_histogram(&prices)),
                cache_control: HISTOGRAM_KEPT,
            });
        }
        let first_page = f.offset == 0;
        let wants_facets = first_page && p.get("facets") != Some("0");
        let facets = async {
            if !wants_facets {
                return Ok(FacetCounts::default());
            }
            let source = Arc::new(RequestFeeds {
                feeds: me.feeds.clone(),
                memo: memo.clone(),
            });
            let question = FacetCountOptions {
                search_params: p.clone(),
                inferred_district: Some(f.inferred_district.clone()),
                sale_scope_from_words: f.sale_scope_from_words,
                intent_scope_from_words: f
                    .intent_scope_from_words
                    .map(|intent| intent_word(intent).to_owned()),
                dimensions: None,
                province_values: Some(
                    PROVINCE_NAMES_EN
                        .iter()
                        .map(|name| (*name).to_owned())
                        .collect(),
                ),
                now: Some(now),
            };
            let counts = compute_facet_counts(&me.facets, &source, question).await?;
            Ok::<_, FeedError>((*counts).clone())
        };
        // Both to their end: a read dropped half way would cost its connection.
        let (facets, page) = tokio::join!(facets, self.page(memo, p, o, now, &f));
        let (mut page, cache_control) = page?;
        page.facets = facets?;
        if wants_facets && let Some(category) = chosen_category(&f) {
            let counts: Vec<(String, i64)> = page
                .subcategory_counts
                .iter()
                .map(|(slug, n)| (slug.clone(), *n))
                .collect();
            let rail = subcategory_dimension(category, page.category_total, &counts);
            page.facets.subcategory = Some(rail);
        }
        Ok(FeedPayload {
            body: FeedBody::Feed(Box::new(page)),
            cache_control,
        })
    }

    /// Everything but the counts of the chips.
    async fn page(
        &self,
        memo: &RequestMemo,
        p: &Query,
        o: PayloadOptions,
        now: DbTime,
        f: &FeedFilters,
    ) -> Result<(FeedPage, &'static str), FeedError> {
        let me = &*self.0;
        let order = feed_order_by(&f.sort);
        let (and_filters, structural) = (f.without(&[]), f.without(&[Tag::Text]));
        let ranked = me.semantic.semantic_rank(SemanticArgs {
            q: f.q.as_deref(),
            loose_match: f.loose_match,
            featured_only: f.featured_only,
            sort: &f.sort,
            category: f.category.as_deref(),
            price_min: f.price_min,
            price_max: f.price_max,
            offset: f.offset,
            limit: f.limit,
            structural: &structural,
            and_filters: &and_filters,
            order_by: order,
            teachers: f.teachers_in,
            no_ai: o.no_ai,
        });
        let ranked = ranked.await?;

        // ⛔ Only the home page's own feed, which no filter, word or sort has touched: goods get their seats, and nothing in it leads to
        // another site. The home page cuts its first cards from the same rows. The counts of the chips are not narrowed: a tap leaves
        // this feed.
        let pairs: Vec<(String, String)> = p
            .iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        let goods_seats = goods_seats_for(&pairs);
        let r#where = f.all();
        let feed = if goods_seats {
            in_app_only(r#where.clone())
        } else {
            r#where.clone()
        };

        let category = chosen_category(f);
        let plans = match category {
            Some(category) => self.sub_plans(memo, p, category, now, f).await?,
            None => Vec::new(),
        };
        let all_of_category = plans
            .iter()
            .find(|plan| plan.targets.iter().any(String::is_empty))
            .or(plans.first())
            .map(|plan| ListingWhere::And(plan.base.clone()));

        let total = async {
            match &ranked.listings {
                Some(_) => Ok(ranked.total),
                None => me.feeds.count_listings_cached(&feed).await,
            }
        };
        let rows = async {
            match &ranked.listings {
                Some(rows) => Ok(rows.clone().into()),
                None => self.rows(p, f, &r#where, &feed, goods_seats).await,
            }
        };
        let category_total = async {
            match &all_of_category {
                Some(r#where) => me.feeds.count_listings_cached(r#where).await,
                None => Ok(0),
            }
        };
        let subcategory_counts = async {
            let mut counts = IndexMap::new();
            for plan in &plans {
                let found = me.feeds.subcategory_counts(&plan.base).await?;
                let wanted = found
                    .iter()
                    .filter(|(slug, _)| plan.every() || plan.targets.contains(slug));
                counts.extend(wanted.cloned());
            }
            Ok::<_, FeedError>(counts)
        };
        let (rows, total, category_total, subcategory_counts) =
            tokio::join!(rows, total, category_total, subcategory_counts);
        let (rows, total): (Rows, i64) = (rows?, total?);
        let (category_total, subcategory_counts) = (category_total?, subcategory_counts?);

        let mut cards = rows
            .rows
            .into_iter()
            .enumerate()
            .map(|(at, row)| {
                let class = rows.classes.as_ref().and_then(|c| *c.get(at)?);
                (row, class)
            })
            .collect::<Vec<_>>();
        if let Some(first) = given(f.priority_category.as_deref()).filter(|c| *c != "all") {
            // The sort is stable: within the category, and outside it, the order stays.
            cards.sort_by_key(|(row, _)| row.category.slug != first);
        }

        let lang = given(p.get("lang"));
        let related = async {
            if !wants_related_rail(f.offset, f.q.as_deref(), total) {
                return None;
            }
            let rows = cards.iter().map(|(row, _)| row.clone()).collect();
            self.related(p, f, rows, now).await
        };
        let preview = p.get("adpreview") == Some("1");
        let ad = async {
            if o.ads && ad_eligible_request(p, f.offset, false) {
                let creatives = p.get("adc") == Some("1");
                let picked = me.neighbours.pick_ad(&feed, lang, now, creatives, preview);
                picked.await
            } else {
                AdPick {
                    listing: None,
                    creative: None,
                }
            }
        };
        let listings = async {
            let cards = cards.iter().map(|(row, class)| {
                let mut card = serialize_listing_card(row, now)?;
                card.match_class = class.map(|class| match class {
                    MatchClass::Title => "title".to_owned(),
                    MatchClass::Aside => "aside".to_owned(),
                });
                Ok(card)
            });
            let cards = cards.collect::<Result<Vec<_>, FeedError>>()?;
            Ok::<_, FeedError>(localize_listing_titles(&me.listings.db, cards, lang).await)
        };
        let (listings, related, ad) = tokio::join!(listings, related, ad);
        let organic = listings?.into_iter().map(Box::new).map(FeedCard::Listing);
        let cache_control = if ranked.ai_skipped || preview {
            NOT_KEPT
        } else if ad.creative.is_some() {
            CREATIVE_KEPT
        } else {
            FEED_KEPT
        };
        let page = FeedPage {
            listings: match ad.listing {
                Some(listing) => with_ad(organic.collect(), Some(FeedCard::Ad(listing))),
                None => organic.collect(),
            },
            total,
            offset: f.offset,
            limit: f.limit,
            subcategory_counts,
            category_total,
            facets: FacetCounts::default(),
            inferred_district: f.inferred_district.clone(),
            related,
            ad_creative: ad.creative,
        };
        Ok((page, cache_control))
    }

    /// The bases of the subcategory counts: each is counted as a tap on it filters, and a tap drops the filters the subcategory does not
    /// offer. One plan for all when no tap drops any.
    async fn sub_plans(
        &self,
        memo: &RequestMemo,
        p: &Query,
        category: &str,
        now: DbTime,
        f: &FeedFilters,
    ) -> Result<Vec<SubPlan>, FeedError> {
        let Some(taps) = subcategory_drop_plan(p, category) else {
            return Ok(vec![SubPlan {
                targets: Vec::new(),
                base: f.without(&[Tag::Subcategory, Tag::Text]),
            }]);
        };
        let mut groups: IndexMap<Vec<String>, Vec<String>> = IndexMap::new();
        for (target, drops) in taps {
            groups.entry(drops).or_default().push(target);
        }
        let mut plans = Vec::new();
        for (drops, targets) in groups {
            let mut p = released_params(
                p,
                ReleaseKey::Subcategory,
                Some(f.inferred_district.as_deref()),
                f.sale_scope_from_words,
                f.intent_scope_from_words.map(intent_word),
            );
            for name in &drops {
                p.delete(name);
            }
            let o = FeedOptions::at(now);
            let filters = self.0.feeds.build_feed_filters(Some(memo), &p, &o);
            let base = filters.await?.without(&[]);
            plans.push(SubPlan { targets, base });
        }
        Ok(plans)
    }

    /// The page's rows where Vertex did not rank them.
    async fn rows(
        &self,
        p: &Query,
        f: &FeedFilters,
        r#where: &ListingWhere,
        feed: &ListingWhere,
        goods_seats: bool,
    ) -> Result<Rows, FeedError> {
        let me = &*self.0;
        let order = feed_order_by(&f.sort);
        // ⛔ The order of a search is its answer: no dealing by seller.
        let mut ranked = me
            .keywords
            .keyword_rank(KeywordArgs {
                q: f.q.as_deref(),
                loose_match: f.loose_match,
                featured_only: f.featured_only,
                sort: &f.sort,
                offset: f.offset,
                limit: f.limit,
                where_: r#where,
                order_by: order,
                teachers: f.teachers_in,
            })
            .await;
        if let Some(rows) = ranked.listings.take() {
            let classes = rows.iter().map(|row| ranked.match_class_of(&row.id));
            return Ok(Rows {
                classes: Some(classes.collect()),
                rows,
            });
        }
        let offset = usize::try_from(f.offset).unwrap_or(0);
        let limit = usize::try_from(f.limit).unwrap_or(0);
        if !diversity_applies_to(&f.sort) {
            let page = me.listings.card_page(feed.clone(), order, offset, limit);
            return Ok(page.await?.into());
        }
        let deal = FeedOpts {
            shared_seats: shared_seats_for(p.get("subcategory"), p.get("category")),
            goods_seats,
            // The filter already has the decision about teachers.
            teachers: true,
            fresh: false,
        };
        let head = if f.category.as_deref() == Some(JOBS_CATEGORY_SLUG) {
            let jobs = me.feeds.paid_jobs();
            jobs.first_head(&me.window, feed.clone(), order, deal)
                .await?
        } else {
            me.window.head(feed.clone(), order, deal).await?
        };
        // ⛔ At every offset, not on the first page only: a later page must leave out what the head already showed.
        let page = feed_page_after_head(
            &*me.listings,
            &head,
            feed.clone(),
            order,
            offset,
            limit,
            f.teachers_in,
        );
        Ok(page.await?.into())
    }

    /// More of the same kind under a search that found little. It never costs the answer more than [`RELATED_DEADLINE`].
    async fn related(
        &self,
        p: &Query,
        f: &FeedFilters,
        rows: Vec<CardRow>,
        now: DbTime,
    ) -> Option<RelatedRail> {
        let me = &*self.0;
        let rail = Rail {
            listings: (*me.listings).clone(),
            neighbours: Arc::clone(&me.neighbours),
        };
        let hidden = me.feeds.hidden_shops(p);
        let owned = |value: Option<&str>| value.map(str::to_owned);
        let (category, subcategory) = (f.category.clone(), owned(p.get("subcategory")));
        let lang = owned(given(p.get("lang")));
        let work = async move {
            let rows: Vec<AnswerRow<'_>> = rows.iter().map(AnswerRow::from).collect();
            let (category, subcategory) = (category.as_deref(), subcategory.as_deref());
            let found = related_rail(&rail, &rows, category, subcategory, &hidden, now).await;
            match found {
                Ok(Some(mut found)) => {
                    let cards = std::mem::take(&mut found.listings);
                    let db = &rail.listings.db;
                    found.listings = localize_listing_titles(db, cards, lang.as_deref()).await;
                    Some(found)
                }
                Ok(None) => None,
                Err(error) => {
                    tracing::error!(%error, op = "feed.related-rail");
                    None
                }
            }
        };
        within_deadline(work, RELATED_DEADLINE, None).await
    }
}

impl SubPlan {
    /// One plan for every subcategory.
    fn every(&self) -> bool {
        self.targets.is_empty()
    }
}

/// The category of the address, unless it is `all`.
fn chosen_category(f: &FeedFilters) -> Option<&str> {
    f.category.as_deref().filter(|category| *category != "all")
}
