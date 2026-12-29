//! `src/app/api/search/suggest/route.ts`; unit `area:search#1`, note `area-search-1.md`.
//!
//! The typeahead. A refused caller and a word of one letter get the empty answer with status 200. The product lines, the aisle
//! and the brand chips are optional: each may hold the answer by [`ENTITY_GRACE`] after the listings are in, and no longer.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::{
    Extension, Router,
    extract::{RawQuery, State},
    response::{IntoResponse, Response},
};
use eno_base::brand_normalize::normalize_brand;
use eno_base::district_query::{
    DistrictInference, has_plain_text_fallback, infer_district_from_query,
};
use eno_base::fold::fold;
use eno_base::listing_where::{Column, ListingOrder, ListingWhere, Scalar, Test, push_order};
use eno_base::price_unit::display_price_unit;
use eno_base::retired_categories::UNLINKED_CATEGORIES;
use eno_base::search_match::{Pred, text_clauses};
use eno_base::search_synonyms::{IntentType, split_condition_words, split_intent_words};
use eno_base::text_relevance::{ParsedQuery, RelevanceRow, parse_search_query};
use eno_core::cx::{Cx, Error};
use eno_core::district_slug::DistrictDirectory;
use eno_core::edition_scope::{ListingScope, RequestMemo};
use eno_db::sqlx::{self, FromRow, Postgres, QueryBuilder, Row, postgres::PgRow};
use eno_db::{BoxFuture, Db, DbError, DbTime, Window, float15};
use eno_guard::{ApiError, ClientIp, only_get};
use futures_util::future::{join, join_all, join3};
use js_compat::{
    json,
    text::{trim, utf16_len, utf16_slice},
    url::Query,
};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::feed_diversity::{Diversifiable, ModelScope, RailOptions, RailRow, diversify_rail};
use crate::feed_query::{Feeds, words_where};
use crate::keyword_rank::{
    Pools, RANK_COLUMNS, RANK_FROM, RANK_ORDER, RankRow, RankSource, Rankable, rank_candidates,
    relevance_order,
};
use crate::live_brands::LiveBrands;
use crate::ranked_page::PageSource;
use crate::routes::search_resolve::{Scope, answer, listing_scope, scope_of};
use crate::search_suggest_suggest_entities::{
    BrandKeyed, Cat, Entities, LineCandidate, LineStats, PickOpts, ScopeRow, aisle_evidence,
    brand_rank, has_marks, line_candidates, live_with, pick_scope, settled,
};
use crate::serialize::CardRow;
use crate::spell_correct::{VocabCache, correct_query};

const CACHE: &str = "public, max-age=10, stale-while-revalidate=30";
/// How long an optional row may hold the answer once the listings are in.
const ENTITY_GRACE: Duration = Duration::from_millis(150);

/// The process memory of the route.
#[derive(Default)]
struct Site {
    scope: Scope,
    districts: OnceLock<DistrictDirectory>,
    vocab: VocabCache,
    entities: Entities,
    live: OnceLock<LiveBrands>,
    feeds: OnceLock<Feeds>,
}

impl Site {
    /// The feed's filter builder, for the count of a product line.
    fn feeds(&self, cx: &Cx) -> Result<&Feeds, Error> {
        if let Some(feeds) = self.feeds.get() {
            return Ok(feeds);
        }
        let edition = scope_of(cx, &self.scope)?.clone();
        Ok(self.feeds.get_or_init(|| Feeds::new(cx, edition)))
    }

    /// The minute's brand counts of this route, made on the first request: [`Cx`] has no place for them.
    fn live(&self, cx: &Cx) -> Result<&LiveBrands, Error> {
        if let Some(live) = self.live.get() {
            return Ok(live);
        }
        let scope = crate::categories::scope_of(cx)?;
        Ok(self
            .live
            .get_or_init(|| LiveBrands::new(cx.db.clone(), scope)))
    }
}

pub fn routes() -> Router<Cx> {
    Router::new()
        .route("/api/search/suggest", only_get(get))
        .layer(Extension(Arc::<Site>::default()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    title: String,
    title_vi: Option<String>,
    price: f64,
    currency: String,
    price_unit: String,
    location: String,
    image: Option<String>,
    category_slug: String,
    listing_type: String,
    linked: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CategoryChip {
    slug: String,
    name: String,
    name_vi: String,
}

#[derive(Serialize)]
struct BrandChip {
    slug: String,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LineRow {
    brand: String,
    brand_name: String,
    line: String,
    category: String,
    count: i64,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Suggestions {
    q: String,
    listings: Vec<Item>,
    categories: Vec<CategoryChip>,
    brands: Vec<BrandChip>,
    lines: Vec<LineRow>,
    scope: Option<ScopeRow>,
    did_you_mean: Option<String>,
}

async fn get(
    State(cx): State<Cx>,
    Extension(site): Extension<Arc<Site>>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    RawQuery(query): RawQuery,
) -> Response {
    // The `?` is put back because `URLSearchParams` drops one, and the URL's own is already gone.
    let query = query.map_or_else(Query::default, |q| Query::parse(&format!("?{q}")));
    // A pair cut in half by the 80th unit is U+FFFD here.
    let q = utf16_slice(trim(query.get("q").unwrap_or("")), 0, Some(80));
    let empty = |q: String| Suggestions {
        q,
        ..Suggestions::default()
    };
    if utf16_len(&q) < 2 {
        return answer(&empty(q), None);
    }
    let limit = cx
        .db
        .rate_limit("search-suggest", &ip, 120, Window::minutes(1))
        .await;
    if !limit.success {
        return answer(&empty(q), None);
    }
    match suggest(&cx, &site, &q).await {
        Ok(Some(body)) => answer(&body, Some(CACHE)),
        Ok(None) => answer(&empty(q), None),
        Err(error) => ApiError::from(error).into_response(),
    }
}

// ---- the listings ----

#[derive(Clone, Debug)]
pub struct SuggestRow {
    rank: RankRow,
    price: f64,
    currency: String,
    price_unit: String,
    location: String,
    images: Vec<Value>,
    listing_type: String,
    affiliate_url: Option<String>,
}

/// `JSON.parse(images || '[]')`, and nothing for what is no list.
fn image_list(stored: &str) -> Vec<Value> {
    match json::parse(stored) {
        Ok(Value::Array(images)) => images,
        _ => Vec::new(),
    }
}

impl FromRow<'_, PgRow> for SuggestRow {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            rank: RankRow::from_row(row)?,
            price: float15(row.try_get("price")?),
            currency: row.try_get("currency")?,
            price_unit: row.try_get("priceUnit")?,
            location: row.try_get("location")?,
            images: image_list(row.try_get("images")?),
            listing_type: row.try_get("listingType")?,
            affiliate_url: row.try_get("affiliateUrl")?,
        })
    }
}

impl Rankable for SuggestRow {
    fn id(&self) -> &str {
        &self.rank.id
    }
    fn seller_id(&self) -> &str {
        &self.rank.seller_id
    }
    fn relevance(&self) -> &RelevanceRow {
        &self.rank.text
    }
    fn trust(&self) -> i32 {
        self.rank.seller_trust_score
    }
    fn posted_at_ms(&self) -> i64 {
        self.rank.posted_at.millis()
    }
    fn rank_score(&self) -> f64 {
        self.rank.rank_score
    }
}

impl Diversifiable for SuggestRow {
    fn id(&self) -> &str {
        &self.rank.id
    }
    fn seller_id(&self) -> Option<&str> {
        Some(&self.rank.seller_id)
    }
    fn subcategory_slug(&self) -> Option<&str> {
        self.rank.text.subcategory_slug.as_deref()
    }
    fn listing_type(&self) -> Option<&str> {
        Some(&self.listing_type)
    }
    fn condition(&self) -> Option<&str> {
        None
    }
    fn category_slug(&self) -> Option<&str> {
        Some(&self.rank.text.category.slug)
    }
}

impl RailRow for SuggestRow {
    fn cover(&self) -> Option<&str> {
        self.images.first().and_then(Value::as_str)
    }
    fn brand_slug(&self) -> Option<&str> {
        self.rank.text.brand_slug.as_deref()
    }
    fn model(&self) -> Option<&str> {
        self.rank.text.model.as_deref()
    }
}

/// The candidate read over the listings, with the wider row.
///
/// Postgres does not tell a login under row security how common a word is (`LIKE` is not leakproof, so its planner leaves the statistics
/// aside) and always plans for a rare one: it collects every match before it sorts them. For a word that thousands of rows have,
/// [`push_walk`] reads the rows in their order instead, and stops when it has enough.
#[derive(Clone, Debug)]
pub struct Candidates(pub Db);

/// What a row has beside [`RANK_COLUMNS`].
const MORE_COLUMNS: &str = r#", l.price, l.currency, l."priceUnit", l.location, l.images, l."listingType", l."affiliateUrl""#;
/// The same, `RANK_COLUMNS`' own and what joins, limits and orders, as columns of `"Listing"`.
pub(crate) const WALKED: [&str; 20] = [
    "id",
    "sellerId",
    "title",
    "titleVi",
    "model",
    "brandSlug",
    "subcategorySlug",
    "sellerTrustScore",
    "postedAt",
    "rankScore",
    "categoryId",
    "price",
    "currency",
    "priceUnit",
    "location",
    "images",
    "listingType",
    "affiliateUrl",
    "verified",
    "status",
];

/// The titles, and each in lower case.
pub(crate) const LOWERED: [(Column, Column); 3] = [
    (Column::Title, Column::TitleLower),
    (Column::TitleVi, Column::TitleViLower),
    (Column::Model, Column::ModelLower),
];

/// How many rows are looked at to learn how common a word is. All a rare word loses, and most unfinished ones are rare.
pub(crate) const SAMPLE: usize = 150;
/// They stand behind so many others: the head of the list is often one shop's goods and says little about the rest.
const BEHIND: usize = 1_000;
/// With so many matches in the sample, walking until 40 are found is cheaper than collecting all.
const COMMON: i64 = 8;
/// How far to walk for a common word: it can be common in the texts and rare in the titles.
const FAR: usize = 3_000;

pub(crate) fn columns_of(filter: &ListingWhere, out: &mut BTreeSet<&'static str>) {
    match filter {
        ListingWhere::And(parts) | ListingWhere::Or(parts) => {
            parts.iter().for_each(|part| columns_of(part, out));
        }
        ListingWhere::Not(inner) => columns_of(inner, out),
        ListingWhere::Is(column, _) => {
            out.insert(column.as_str());
        }
        ListingWhere::CategorySlug(_) => {
            out.insert(Column::CategoryId.as_str());
        }
    }
}

/// The first `take` matches of `filter` by [`RANK_ORDER`] among the first `within` live rows of that order. `filter` must ask for live rows
/// itself ([`live_with`]): `take` rows are then the first of all matches, fewer say nothing about the rest.
///
/// The inner LIMIT is what keeps the filter out of the choice of the index.
pub fn push_walk(
    q: &mut QueryBuilder<Postgres>,
    filter: &ListingWhere,
    take: usize,
    within: usize,
) {
    let mut columns = BTreeSet::from(WALKED);
    columns_of(filter, &mut columns);
    q.push("SELECT ").push(RANK_COLUMNS).push(MORE_COLUMNS);
    push_rows(q, &columns);
    push_order(q, "l", &RANK_ORDER);
    push_limit(q, within);
    q.push(r#") l JOIN "Category" c ON c.id = l."categoryId" WHERE "#);
    filter.push_sql(q, "l");
    push_order(q, "l", &RANK_ORDER);
    push_limit(q, take);
}

/// How many of the [`SAMPLE`] rows `filter` holds for.
pub fn push_sample(q: &mut QueryBuilder<Postgres>, filter: &ListingWhere) {
    q.push("SELECT count(*)");
    push_sampled(q, &[filter]);
    q.push(" WHERE ");
    filter.push_sql(q, "l");
}

/// ` FROM (…) l`: the [`SAMPLE`] rows, with the columns that `filters` read.
pub(crate) fn push_sampled(q: &mut QueryBuilder<Postgres>, filters: &[&ListingWhere]) {
    let mut columns = BTreeSet::from(["id"]);
    filters
        .iter()
        .for_each(|filter| columns_of(filter, &mut columns));
    push_rows(q, &columns);
    // Without the id, which would have all of these rows sorted once more: which of two equal ones is counted matters to nobody.
    q.push(r#" ORDER BY l."rankScore" DESC"#);
    push_limit(q, SAMPLE);
    q.push(" OFFSET ");
    q.push_bind(i64::try_from(BEHIND).unwrap_or(i64::MAX));
    q.push(") l");
}

/// ` FROM (`: these columns of the live rows, not yet in an order.
pub(crate) fn push_rows(q: &mut QueryBuilder<Postgres>, columns: &BTreeSet<&'static str>) {
    for (at, column) in columns.iter().copied().enumerate() {
        q.push(if at == 0 { " FROM (SELECT " } else { ", " });
        match LOWERED.iter().find(|(_, lower)| lower.as_str() == column) {
            Some((of, _)) => {
                q.push("lower(l.\"").push(of.as_str()).push("\") AS \"");
            }
            None => {
                q.push("l.\"");
            }
        }
        q.push(column).push("\"");
    }
    q.push(r#" FROM "Listing" l WHERE l.verified AND l.status = 'active'"#);
}

fn push_limit(q: &mut QueryBuilder<Postgres>, rows: usize) {
    q.push(" LIMIT ");
    q.push_bind(i64::try_from(rows).unwrap_or(i64::MAX));
}

impl Candidates {
    async fn fetch(&self, mut q: QueryBuilder<Postgres>) -> Result<Vec<SuggestRow>, String> {
        q.build_query_as()
            .fetch_all(&self.0)
            .await
            .map_err(|error| DbError::from(error).to_string())
    }

    async fn walk(
        &self,
        filter: &ListingWhere,
        take: usize,
        within: usize,
    ) -> Result<Vec<SuggestRow>, String> {
        let mut q = QueryBuilder::new("");
        push_walk(&mut q, filter, take, within);
        self.fetch(q).await
    }

    /// Whether `filter`, which may be about any row, holds for a good part of the live ones.
    ///
    /// # Errors
    /// The database's.
    async fn is_common(&self, filter: &ListingWhere) -> Result<bool, String> {
        let mut q = QueryBuilder::new("");
        push_sample(&mut q, filter);
        let found: i64 = q
            .build_query_scalar()
            .fetch_one(&self.0)
            .await
            .map_err(|error| DbError::from(error).to_string())?;
        Ok(found >= COMMON)
    }

    /// The first `take` matches of all.
    async fn first(
        &self,
        filter: ListingWhere,
        take: usize,
        common: bool,
    ) -> Result<Vec<SuggestRow>, String> {
        if common {
            let rows = self.walk(&filter, take, FAR).await?;
            if rows.len() >= take {
                return Ok(rows);
            }
        }
        self.rank_rows(filter, &RANK_ORDER, take).await
    }
}

/// The typeahead pages nothing: these two are the ranker's other users'.
const NO_PAGES: &str = "the typeahead reads no pages";

impl PageSource for Candidates {
    type Error = String;

    fn scope(&self, _: ListingWhere, _: bool) -> BoxFuture<'_, Result<ListingWhere, String>> {
        Box::pin(async { Err(NO_PAGES.to_owned()) })
    }
    fn cards(&self, _: ListingWhere) -> BoxFuture<'_, Result<Vec<CardRow>, String>> {
        Box::pin(async { Err(NO_PAGES.to_owned()) })
    }
    fn card_page<'a>(
        &'a self,
        _: ListingWhere,
        _: &'a [ListingOrder],
        _: usize,
        _: usize,
    ) -> BoxFuture<'a, Result<Vec<CardRow>, String>> {
        Box::pin(async { Err(NO_PAGES.to_owned()) })
    }
}

impl RankSource for Candidates {
    type Rank = SuggestRow;

    fn rank_rows<'a>(
        &'a self,
        filter: ListingWhere,
        order: &'a [ListingOrder],
        take: usize,
    ) -> BoxFuture<'a, Result<Vec<SuggestRow>, String>> {
        Box::pin(async move {
            let mut q = QueryBuilder::<Postgres>::new("SELECT ");
            q.push(RANK_COLUMNS).push(MORE_COLUMNS);
            q.push(" FROM ").push(RANK_FROM).push(" WHERE ");
            filter.push_sql(&mut q, "l");
            push_order(&mut q, "l", order);
            push_limit(&mut q, take);
            self.fetch(q).await
        })
    }

    fn rank_pools<'a>(
        &'a self,
        scoped: &'a ListingWhere,
        strong: Option<ListingWhere>,
        take_a: usize,
        take_b: usize,
    ) -> Pools<'a, SuggestRow, String> {
        Box::pin(async move {
            let both = strong.map(|strong| ListingWhere::And(vec![scoped.clone(), strong]));
            // Every row of pool B has the words of pool A, so one sample does for both.
            let common = self.is_common(scoped).await?;
            let pool_b = async {
                match both {
                    Some(both) => self.first(both, take_b, common).await,
                    None => Ok(Vec::new()),
                }
            };
            let (a, b) = join(self.first(scoped.clone(), take_a, common), pool_b).await;
            Ok((a?, b?))
        })
    }
}

/// How one request reads its words.
struct Words<'a> {
    q: &'a str,
    asked_condition: bool,
    intent: Option<IntentType>,
}

impl<'a> Words<'a> {
    fn of(q: &'a str) -> Self {
        let (rest, asked_condition) = split_condition_words(q);
        let (_, intent, _) = split_intent_words(&rest);
        Self {
            q,
            asked_condition,
            intent,
        }
    }

    /// The words searched for, without the condition and intent words.
    fn text(&self, reading: Option<&DistrictInference>) -> String {
        let read = reading.map_or(self.q, |r| r.rest.as_str());
        split_intent_words(&split_condition_words(read).0).0
    }

    /// The `AND` list of the typeahead's filter, the district apart. None: a word holds a NUL, which Postgres refuses.
    fn clauses(
        &self,
        reading: Option<&DistrictInference>,
        scoped: bool,
    ) -> Option<Vec<ListingWhere>> {
        let text = self.text(reading);
        let words = text_clauses(&fold(&text), Some(&text));
        if words.iter().any(holds_nul) {
            return None;
        }
        let mut and: Vec<ListingWhere> = words.iter().map(words_where).collect();
        let listing_type = |value: &str| {
            let value = Scalar::Text(value.to_owned());
            ListingWhere::Is(Column::ListingType, Test::Equals(value))
        };
        if let Some(intent) = self.intent.filter(|_| scoped) {
            and.push(listing_type(match intent {
                IntentType::Rent => "rent",
                IntentType::Sell => "sell",
                IntentType::Job => "job",
            }));
        } else if self.asked_condition && text.is_empty() && self.intent.is_none() {
            // Condition words alone are the browse of goods for sale.
            and.push(listing_type("sell"));
        }
        Some(and)
    }
}

fn holds_nul(pred: &Pred) -> bool {
    match pred {
        Pred::Like { v, .. } => v.contains('\0'),
        Pred::And(parts) | Pred::Or(parts) => parts.iter().any(holds_nul),
        Pred::Not(inner) => holds_nul(inner),
    }
}

struct Request<'a> {
    cx: &'a Cx,
    site: &'a Site,
    memo: RequestMemo,
    scope: ListingScope,
}

impl Request<'_> {
    /// None as in [`Words::clauses`].
    async fn filter(
        &self,
        words: &Words<'_>,
        reading: Option<&DistrictInference>,
        scoped: bool,
    ) -> Result<Option<ListingWhere>, Error> {
        let Some(mut and) = words.clauses(reading, scoped) else {
            return Ok(None);
        };
        if let Some(reading) = reading {
            let edition = scope_of(self.cx, &self.site.scope)?;
            let districts = self
                .site
                .districts
                .get_or_init(|| DistrictDirectory::new(self.cx.db.clone(), edition.clone()));
            let district = districts
                .search_scope(Some(&self.memo), reading.slug)
                .await
                .map_err(|error| Error::Other(error.to_string()))?;
            and.extend(district);
        }
        Ok(Some(self.scope.and_onto(live_with(and))))
    }
}

struct Picked {
    listings: Vec<SuggestRow>,
    evidence: indexmap::IndexMap<String, u32>,
    marked: bool,
}

/// Ranked as Enter ranks them, then one row per model and no cover twice.
fn pick(rows: &[SuggestRow], query: &ParsedQuery, now_ms: i64) -> Picked {
    let ordered = relevance_order(rows, query, now_ms);
    let list = ordered.strong.into_iter().chain(ordered.weak).collect();
    let options = RailOptions {
        per_seat: None,
        model_scope: ModelScope::Global,
        shared_seats: false,
        interleave: false,
        ..RailOptions::new(6)
    };
    Picked {
        listings: diversify_rail(list, options),
        evidence: aisle_evidence(rows, query),
        marked: query.typed.iter().any(|t| has_marks(t)),
    }
}

async fn suggest_for(cx: &Cx, filter: &ListingWhere, text: &str) -> Result<Picked, Error> {
    let query = parse_search_query(text);
    let rows = rank_candidates(&Candidates(cx.db.clone()), filter, &query, 40, 40)
        .await
        .map_err(Error::Other)?;
    Ok(pick(&rows, &query, DbTime::now().millis()))
}

/// The six rows, with the two nets: a district reading that finds nothing gives way to the plain words, and a listing type
/// that the words chose gives way to the same words without it. None as in [`Words::clauses`].
async fn listings_chain(
    request: &Request<'_>,
    words: &Words<'_>,
    inferred: Option<&DistrictInference>,
    first: &ListingWhere,
) -> Result<Option<Picked>, Error> {
    let mut reading = inferred;
    let mut found = suggest_for(request.cx, first, &words.text(reading)).await?;
    if found.listings.is_empty() && inferred.is_some_and(has_plain_text_fallback) {
        reading = None;
        let Some(filter) = request.filter(words, None, true).await? else {
            return Ok(None);
        };
        found = suggest_for(request.cx, &filter, &words.text(None)).await?;
    }
    if found.listings.is_empty() && words.intent.is_some() {
        let Some(filter) = request.filter(words, reading, false).await? else {
            return Ok(None);
        };
        found = suggest_for(request.cx, &filter, &words.text(reading)).await?;
    }
    Ok(Some(found))
}

// ---- categories, brands, did you mean ----

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Category {
    id: String,
    slug: String,
    name: String,
    name_vi: String,
}

/// By name, as every other list of categories.
async fn categories(db: &Db) -> Result<Vec<Category>, DbError> {
    Ok(
        sqlx::query_as(r#"SELECT id, slug, name, "nameVi" FROM "Category" ORDER BY name, id"#)
            .fetch_all(db)
            .await?,
    )
}

/// Four at most, by the folded name in either language; no shelf that nothing links to.
fn category_chips(all: &[Category], folded: &str) -> Vec<CategoryChip> {
    all.iter()
        .filter(|c| !UNLINKED_CATEGORIES.contains(&c.slug.as_str()))
        .filter(|c| fold(&c.name).contains(folded) || fold(&c.name_vi).contains(folded))
        .take(4)
        .map(|c| CategoryChip {
            slug: c.slug.clone(),
            name: c.name.clone(),
            name_vi: c.name_vi.clone(),
        })
        .collect()
}

#[derive(sqlx::FromRow)]
struct BrandRow {
    slug: String,
    name: String,
    normalized: String,
}

impl BrandKeyed for BrandRow {
    fn slug(&self) -> &str {
        &self.slug
    }
    fn normalized(&self) -> &str {
        &self.normalized
    }
}

/// The brands with live listings whose key starts with the typed one; a key of five also matches inside.
async fn matching_brands(
    db: &Db,
    key: &str,
    live: &HashMap<String, i64>,
) -> Result<Vec<BrandRow>, DbError> {
    let slugs: Vec<String> = live.keys().cloned().collect();
    let inside = (utf16_len(key) >= 5).then(|| format!("%{key}%"));
    let rows = sqlx::query_as(
        r#"SELECT slug, name, normalized FROM "Brand"
           WHERE status = 'active' AND slug = ANY($1) AND (normalized LIKE $2 OR COALESCE(normalized LIKE $3, FALSE))
           ORDER BY id"#,
    )
    .bind(slugs)
    .bind(format!("{key}%"))
    .bind(inside)
    .fetch_all(db)
    .await?;
    Ok(brand_rank(rows, key, live))
}

async fn brand_chips(db: Db, live: LiveBrands, key: String) -> Vec<BrandChip> {
    let rows = async {
        let live = live
            .live_brand_counts()
            .await
            .map_err(|error| error.to_string())?;
        matching_brands(&db, &key, &live)
            .await
            .map_err(|error| error.to_string())
    };
    match rows.await {
        Ok(rows) => rows
            .into_iter()
            .map(|b| BrandChip {
                slug: b.slug,
                name: b.name,
            })
            .collect(),
        Err(error) => {
            tracing::error!(%error, "[suggest] brand chips read failed — no brand chips");
            Vec::new()
        }
    }
}

/// A corrected query that finds a live row, or nothing.
async fn did_you_mean(request: &Request<'_>, q: &str, folded: &str) -> Option<String> {
    let live = request.site.live(request.cx).ok()?;
    let fixed = correct_query(&request.cx.db, live, &request.site.vocab, q).await?;
    if fixed.is_empty() || fold(&fixed) == folded {
        return None;
    }
    // Read as Enter reads it: the condition words filter nothing.
    let (rest, _) = split_condition_words(&fixed);
    let clauses = text_clauses(&fold(&rest), Some(&rest))
        .iter()
        .map(words_where)
        .collect();
    let filter = request.scope.and_onto(live_with(clauses));
    let mut query = QueryBuilder::<Postgres>::new(r#"SELECT l.id FROM "Listing" l WHERE "#);
    filter.push_sql(&mut query, "l");
    query.push(" LIMIT 1");
    let hit: Result<Option<String>, _> = query
        .build_query_scalar()
        .fetch_optional(&request.cx.db)
        .await;
    match hit {
        Ok(hit) => hit.map(|_| fixed),
        Err(error) => {
            let error = DbError::from(error);
            tracing::error!(%error, "[suggest] did-you-mean failed — no row");
            None
        }
    }
}

// ---- the answer ----

/// Gives places to the optional reads when dropped, so that none of them waits for ever.
struct Places(Arc<Semaphore>, usize);

impl Drop for Places {
    fn drop(&mut self) {
        self.0.add_permits(self.1);
    }
}

/// None: the words hold a NUL, a 500 in TypeScript and the empty answer here (DECISIONS-2 27).
async fn suggest(cx: &Cx, site: &Site, q: &str) -> Result<Option<Suggestions>, Error> {
    let folded = fold(q);
    let inferred = infer_district_from_query(Some(q));
    let words = Words::of(q);
    let memo = RequestMemo::new();
    let scope = listing_scope(cx, &site.scope, &memo).await?;
    let request = Request {
        cx,
        site,
        memo,
        scope,
    };
    let Some(first) = request.filter(&words, inferred.as_ref(), true).await? else {
        return Ok(None);
    };

    // At most four places of the pool at once (decision 5). The two ranked pools, the categories and the aisle count have
    // theirs now; the lines and brand chips get the places the first three leave.
    let optional = Arc::new(Semaphore::new(0));
    let listing_places = Places(Arc::clone(&optional), 2);
    let category_place = Places(Arc::clone(&optional), 1);

    // Each runs in a task of its own: one that is late still fills its memo.
    let groups = site.entities.scope_groups(cx, &first);
    let feeds = site.feeds(cx)?;
    let lines: Vec<(LineCandidate, _)> = line_candidates(q, 3)
        .into_iter()
        .map(|c| {
            let read = site
                .entities
                .line_stats(cx, feeds, &c, Arc::clone(&optional));
            (c, read)
        })
        .collect();
    let key = normalize_brand(q);
    let live = site.live(cx)?;
    let brands = (utf16_len(&key) >= 2).then(|| {
        let (db, live, places) = (cx.db.clone(), live.clone(), Arc::clone(&optional));
        let (send, receive) = tokio::sync::oneshot::channel();
        cx.db.spawn_tracked(
            "search-suggest brand chips",
            Duration::from_secs(40),
            async move {
                let chips = match places.acquire().await {
                    Ok(_place) => brand_chips(db, live, key).await,
                    Err(_) => Vec::new(),
                };
                // Nobody need be waiting.
                let _ = send.send(chips);
            },
        );
        receive
    });

    let (found, all) = join(
        async {
            let _places = listing_places;
            listings_chain(&request, &words, inferred.as_ref(), &first).await
        },
        async {
            let _place = category_place;
            categories(&cx.db).await
        },
    )
    .await;
    let (Some(found), all) = (found?, all?) else {
        return Ok(None);
    };

    let lines = async {
        let reads = lines.into_iter().map(async |(c, read)| {
            let stats: Option<LineStats> = settled(read).await.flatten();
            stats.map(|stats| (c, stats))
        });
        // All or nothing: one slow line drops all.
        timeout(ENTITY_GRACE, join_all(reads))
            .await
            .unwrap_or_default()
    };
    let groups = async {
        match groups {
            Some(read) => timeout(ENTITY_GRACE, settled(read))
                .await
                .ok()
                .flatten()
                .unwrap_or_default(),
            None => Vec::new(),
        }
    };
    let brands = async {
        match brands {
            Some(read) => timeout(ENTITY_GRACE, read)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default(),
            None => Vec::new(),
        }
    };
    let (lines, groups, brands) = join3(lines, groups, brands).await;

    let categories = category_chips(&all, &folded);
    let by_id: HashMap<String, Cat> = all
        .into_iter()
        .map(|c| {
            let cat = Cat {
                slug: c.slug,
                name: c.name,
                name_vi: c.name_vi,
            };
            (c.id, cat)
        })
        .collect();
    let mut line_rows: Vec<LineRow> = lines
        .into_iter()
        .flatten()
        .filter_map(|(c, stats)| {
            Some(LineRow {
                brand: c.brand,
                brand_name: stats.brand_name,
                line: c.line,
                category: by_id.get(&stats.category_id)?.slug.clone(),
                count: stats.count,
            })
        })
        .collect();
    line_rows.sort_by_key(|l| std::cmp::Reverse(l.count));
    line_rows.truncate(2);

    let mut seen = HashSet::new();
    let top_categories: Vec<&str> = found
        .listings
        .iter()
        .take(3)
        .map(|l| l.rank.text.category.slug.as_str())
        .filter(|slug| seen.insert(*slug))
        .collect();
    // Condition words alone name no aisle, and would count every row as naming it.
    let (rest, used) = split_condition_words(q);
    let condition_only = used && trim(&rest).is_empty();
    let scope = if condition_only {
        None
    } else {
        pick_scope(
            &groups,
            &by_id,
            &PickOpts {
                q: Some(q),
                evidence: Some(&found.evidence),
                marked: found.marked,
                top_categories: &top_categories,
            },
        )
    };

    let nothing_else = found.listings.is_empty()
        && brands.is_empty()
        && categories.is_empty()
        && line_rows.is_empty()
        && scope.is_none()
        && inferred.is_none();
    let did_you_mean = if nothing_else {
        did_you_mean(&request, q, &folded).await
    } else {
        None
    };

    Ok(Some(Suggestions {
        listings: found.listings.into_iter().map(item).collect(),
        q: q.to_owned(),
        categories,
        brands,
        lines: line_rows,
        scope,
        did_you_mean,
    }))
}

fn item(row: SuggestRow) -> Item {
    let price_unit = display_price_unit(&row.price_unit, Some(&row.rank.seller_id)).to_owned();
    Item {
        image: row.cover().map(str::to_owned),
        id: row.rank.id,
        title: row.rank.text.title,
        title_vi: row.rank.text.title_vi,
        price: row.price,
        currency: row.currency,
        price_unit,
        location: row.location,
        category_slug: row.rank.text.category.slug,
        listing_type: row.listing_type,
        // Whether there is a link, never the address.
        linked: row.affiliate_url.is_some_and(|url| !url.is_empty()),
    }
}

#[cfg(test)]
#[path = "search_suggest_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;
