//! The reads of `"Listing"` over a [`ListingWhere`], on Postgres: what the rankers, the feed's window, the counts, the rental stock and the
//! `noindex` rule left open as traits.

use std::collections::BTreeSet;
use std::sync::Arc;

use eno_base::listing_where::{ListingOrder, ListingWhere, push_order};
use eno_core::district_slug::DistrictDirectory;
use eno_core::edition_scope::{EditionScope, ListingScope, RequestMemo, ScopeError};
use eno_db::sqlx::postgres::{PgRow, Postgres};
use eno_db::sqlx::{FromRow, QueryBuilder, Row};
use eno_db::{BoxFuture, Db, DbErrorKind, DbTime, float15};
use js_compat::url::Query;

use super::{FeedError, FeedOptions, Feeds, Tag};
use crate::common_words::{Way, WordReads, read_from_rows, read_lowered, walked};
use crate::facet_counts::{FacetSource, Group, read_categories, read_count, read_groups};
use crate::feed_diversity::{
    self, Diversifiable, GOODS_CATEGORY_SLUGS, GOODS_SEAT_ROWS, SHARED_SEAT_SELLERS,
    SHARED_SEAT_SUBCATEGORIES, SeatOptions,
};
use crate::feed_window::{Diversity, FeedSource, SeatRow, SellerRank};
use crate::keyword_rank::{RANK_COLUMNS, RANK_FROM, RankRow, RankSource};
use crate::price_histogram::PriceGroup;
use crate::ranked_page::PageSource;
use crate::rental_journey_stock::StockSource;
use crate::routes::search_suggest::{WALKED, columns_of, push_rows};
use crate::semantic_rank::{SCORE_COLUMNS, ScoreRow, SemanticSource};
use crate::serialize::{CardRow, LISTING_FROM};
use crate::stale_noindex::Departures;

/// `"Listing"` with the edition's scope. Cheap to clone.
#[derive(Clone, Debug)]
pub struct ListingDb {
    pub db: Db,
    pub edition: EditionScope,
    pub districts: DistrictDirectory,
    pub words: WordReads,
    /// What a [`CardRow`] is read from: [`crate::serialize::CARD_COLUMNS`], or [`crate::serialize::SHELF_COLUMNS`] where no teacher is shown.
    pub cards: &'static str,
}

/// `SELECT … WHERE …` over the listings called `l`.
fn select(columns: &str, from: &str, r#where: &ListingWhere) -> QueryBuilder<Postgres> {
    let mut sql = QueryBuilder::new(format!("SELECT {columns} FROM {from} WHERE "));
    r#where.push_sql(&mut sql, "l");
    sql
}

/// The first `take` rows after `skip`, chosen by their ids: only those few are read whole and joined, not every match on its way through the
/// sorting.
fn select_page(
    columns: &str,
    from: &str,
    r#where: &ListingWhere,
    order: &[ListingOrder],
    skip: usize,
    take: usize,
) -> QueryBuilder<Postgres> {
    let mut sql = QueryBuilder::new(format!(
        r#"SELECT {columns} FROM {from} WHERE l.id IN (SELECT l.id FROM "Listing" l WHERE "#
    ));
    r#where.push_sql(&mut sql, "l");
    push_order(&mut sql, "l", order);
    sql.push(" LIMIT ").push_bind(row_count(take));
    sql.push(" OFFSET ").push_bind(row_count(skip)).push(")");
    push_order(&mut sql, "l", order);
    sql
}

/// ` FROM (…) l`: the live rows as they come in `order`, as many as whoever reads them asks for. `filter` is what they are read for; `OFFSET 0`
/// keeps it out of the choice of the index.
fn push_live(
    sql: &mut QueryBuilder<Postgres>,
    filter: &ListingWhere,
    order: &[ListingOrder],
    more: &[&'static str],
) {
    let mut columns: BTreeSet<_> = more.iter().copied().collect();
    columns.extend(["id", "verified", "status"]);
    columns.extend(order.iter().map(|by| by.column.as_str()));
    columns_of(filter, &mut columns);
    push_rows(sql, &columns);
    push_order(sql, "l", order);
    sql.push(" OFFSET 0) l");
}

/// [`select_page`] of a filter that asks for live rows, walked to in their order.
fn walk_page(
    columns: &str,
    from: &str,
    r#where: ListingWhere,
    order: &[ListingOrder],
    skip: usize,
    take: usize,
) -> QueryBuilder<Postgres> {
    let r#where = read_lowered(r#where);
    let mut sql = QueryBuilder::new(format!(
        "SELECT {columns} FROM {from} WHERE l.id IN (SELECT l.id"
    ));
    push_live(&mut sql, &r#where, order, &[]);
    sql.push(" WHERE ");
    r#where.push_sql(&mut sql, "l");
    push_order(&mut sql, "l", order);
    sql.push(" LIMIT ").push_bind(row_count(take));
    sql.push(" OFFSET ").push_bind(row_count(skip)).push(")");
    push_order(&mut sql, "l", order);
    sql
}

/// The candidates of a filter that asks for live rows, walked to in their order.
fn walk_ranks(
    r#where: ListingWhere,
    order: &[ListingOrder],
    take: usize,
) -> QueryBuilder<Postgres> {
    let r#where = read_lowered(r#where);
    let mut sql = QueryBuilder::new(format!("SELECT {RANK_COLUMNS}"));
    push_live(&mut sql, &r#where, order, &WALKED);
    sql.push(r#" JOIN "Category" c ON c.id = l."categoryId" WHERE "#);
    r#where.push_sql(&mut sql, "l");
    push_order(&mut sql, "l", order);
    sql.push(" LIMIT ").push_bind(row_count(take));
    sql
}

/// The table alone.
const LISTING: &str = r#""Listing" l"#;

/// Postgres takes 64 bits; a number past them is past every row.
fn row_count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

impl ListingDb {
    async fn scoped(
        &self,
        r#where: ListingWhere,
        teachers: bool,
    ) -> Result<ListingWhere, FeedError> {
        let scope = self.edition.scoped_listing(None, teachers).await?;
        Ok(scope.and_onto(r#where))
    }

    /// [`WordReads::suited`]
    ///
    /// # Errors
    /// The database's.
    pub async fn suited(
        &self,
        r#where: ListingWhere,
        first: Option<usize>,
    ) -> Result<ListingWhere, ScopeError> {
        self.words.suited(r#where, first).await
    }

    /// `findFirst({ where, select: { id: true } })`: is there one?
    pub(super) async fn any(&self, r#where: &ListingWhere) -> Result<bool, FeedError> {
        let r#where = self.suited(r#where.clone(), Some(1)).await?;
        let mut sql = select("l.id", LISTING, &r#where);
        sql.push(" LIMIT 1");
        let id: Option<String> = sql.build_query_scalar().fetch_optional(&self.db).await?;
        Ok(id.is_some())
    }

    pub(super) async fn count_all(&self, r#where: &ListingWhere) -> Result<i64, FeedError> {
        let r#where = self.suited(r#where.clone(), None).await?;
        Ok(read_count(&self.db, |sql| r#where.push_sql(sql, "")).await?)
    }

    pub(super) async fn by_subcategory(
        &self,
        r#where: &ListingWhere,
    ) -> Result<Arc<[(String, i64)]>, FeedError> {
        let by = ["subcategorySlug"];
        let r#where = self.suited(r#where.clone(), None).await?;
        let groups = read_groups(&self.db, &by, &[], |sql| r#where.push_sql(sql, "")).await?;
        let named = groups.into_iter().filter_map(|group| {
            let slug = group.keys.into_iter().next().flatten()?;
            (!slug.is_empty()).then_some((slug, group.n))
        });
        Ok(named.collect())
    }

    /// `groupBy({ by: ['price'], where, _count })`, the lowest price first.
    ///
    /// # Errors
    /// The database's.
    pub async fn prices(&self, r#where: &ListingWhere) -> Result<Vec<PriceGroup>, FeedError> {
        let r#where = self.suited(r#where.clone(), None).await?;
        let mut sql = select("l.price, count(*)", LISTING, &r#where);
        sql.push(" GROUP BY l.price ORDER BY l.price");
        let groups: Vec<(f64, i64)> = sql.build_query_as().fetch_all(&self.db).await?;
        let groups = groups.into_iter().map(|(price, count)| PriceGroup {
            price: float15(price),
            count,
        });
        Ok(groups.collect())
    }

    /// The cards and the status of each row, in no order.
    pub(super) async fn cards_with_status(
        &self,
        r#where: &ListingWhere,
    ) -> Result<Vec<(CardRow, String)>, FeedError> {
        let mut sql = select(&format!("{}, l.status", self.cards), LISTING_FROM, r#where);
        let rows = sql.build().fetch_all(&self.db).await?;
        let card = |row: &PgRow| Ok((CardRow::from_row(row)?, row.try_get("status")?));
        Ok(rows
            .iter()
            .map(card)
            .collect::<Result<_, eno_db::sqlx::Error>>()?)
    }

    async fn page(
        &self,
        r#where: &ListingWhere,
        order: &[ListingOrder],
        skip: usize,
        take: usize,
    ) -> Result<Vec<CardRow>, FeedError> {
        let first = walked(order, skip.saturating_add(take));
        let r#where = r#where.clone();
        let (cards, from) = (self.cards, LISTING_FROM);
        let mut sql = match self.words.way(&r#where, first).await? {
            Way::Index => select_page(cards, from, &r#where, order, skip, take),
            Way::Rows => {
                let r#where = read_from_rows(r#where);
                select_page(cards, from, &r#where, order, skip, take)
            }
            Way::Walk => walk_page(cards, from, r#where, order, skip, take),
        };
        Ok(sql.build_query_as().fetch_all(&self.db).await?)
    }
}

impl PageSource for ListingDb {
    type Error = FeedError;

    fn scope(
        &self,
        where_: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, FeedError>> {
        Box::pin(self.scoped(where_, teachers))
    }

    fn cards(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Vec<CardRow>, FeedError>> {
        Box::pin(async move {
            // By their ids: no index of words is needed for these few.
            let mut sql = select(self.cards, LISTING_FROM, &read_from_rows(where_));
            Ok(sql.build_query_as().fetch_all(&self.db).await?)
        })
    }

    fn card_page<'a>(
        &'a self,
        where_: ListingWhere,
        order: &'a [ListingOrder],
        skip: usize,
        take: usize,
    ) -> BoxFuture<'a, Result<Vec<CardRow>, FeedError>> {
        Box::pin(async move { self.page(&where_, order, skip, take).await })
    }
}

impl RankSource for ListingDb {
    type Rank = RankRow;

    fn rank_rows<'a>(
        &'a self,
        where_: ListingWhere,
        order: &'a [ListingOrder],
        take: usize,
    ) -> BoxFuture<'a, Result<Vec<RankRow>, FeedError>> {
        Box::pin(async move {
            let mut sql = match self.words.way(&where_, walked(order, take)).await? {
                Way::Index => select_page(RANK_COLUMNS, RANK_FROM, &where_, order, 0, take),
                Way::Rows => {
                    let where_ = read_from_rows(where_);
                    select_page(RANK_COLUMNS, RANK_FROM, &where_, order, 0, take)
                }
                Way::Walk => walk_ranks(where_, order, take),
            };
            Ok(sql.build_query_as().fetch_all(&self.db).await?)
        })
    }
}

impl SemanticSource for ListingDb {
    fn score_rows(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Vec<ScoreRow>, FeedError>> {
        Box::pin(async move {
            let mut sql = select(SCORE_COLUMNS, LISTING, &where_);
            let rows = sql.build().fetch_all(&self.db).await?;
            let score = |row: &PgRow| {
                Ok(ScoreRow {
                    id: row.try_get("id")?,
                    seller_trust_score: row.try_get("sellerTrustScore")?,
                    posted_at: row.try_get("postedAt")?,
                })
            };
            Ok(rows
                .iter()
                .map(score)
                .collect::<Result<_, eno_db::sqlx::Error>>()?)
        })
    }

    fn count(&self, where_: ListingWhere) -> BoxFuture<'_, Result<i64, FeedError>> {
        Box::pin(async move { self.count_all(&where_).await })
    }
}

impl SeatRow for CardRow {
    fn id(&self) -> &str {
        &self.id
    }

    fn seller_id(&self) -> Option<&str> {
        Some(&self.seller_id)
    }

    fn price(&self) -> Option<f64> {
        Some(self.price)
    }

    fn title(&self) -> Option<&str> {
        Some(&self.title)
    }
}

impl Diversifiable for CardRow {
    fn id(&self) -> &str {
        &self.id
    }

    fn seller_id(&self) -> Option<&str> {
        Some(&self.seller_id)
    }

    fn subcategory_slug(&self) -> Option<&str> {
        self.subcategory_slug.as_deref()
    }

    fn listing_type(&self) -> Option<&str> {
        Some(&self.listing_type)
    }

    fn condition(&self) -> Option<&str> {
        self.condition.as_deref()
    }

    fn category_slug(&self) -> Option<&str> {
        Some(&self.category.slug)
    }
}

impl Diversity<CardRow> for ListingDb {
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

    fn is_second_hand_goods(&self, row: &CardRow) -> bool {
        feed_diversity::is_second_hand_goods(row)
    }

    fn merge_round_robin(&self, groups: Vec<Vec<CardRow>>) -> Vec<CardRow> {
        feed_diversity::merge_round_robin(groups)
    }

    fn split_repeated_covers(&self, rows: Vec<CardRow>) -> (Vec<CardRow>, Vec<CardRow>) {
        feed_diversity::split_repeated_covers(rows, |row| Some(&row.images))
    }

    fn diversify_by_seller(
        &self,
        rows: Vec<CardRow>,
        shared_seats: bool,
        goods_seats: bool,
    ) -> Vec<CardRow> {
        let seats = SeatOptions {
            shared_seats,
            goods_seats,
        };
        feed_diversity::diversify_by_seller(rows, seats)
    }
}

impl FeedSource for ListingDb {
    type Row = CardRow;
    type Error = FeedError;

    fn scope(
        &self,
        where_: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, FeedError>> {
        Box::pin(self.scoped(where_, teachers))
    }

    fn rows(
        &self,
        where_: ListingWhere,
        order: Arc<[ListingOrder]>,
        skip: usize,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<CardRow>, FeedError>> {
        Box::pin(async move { self.page(&where_, &order, skip, take).await })
    }

    fn seller_ranks(
        &self,
        where_: ListingWhere,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<SellerRank>, FeedError>> {
        Box::pin(async move {
            let where_ = self.suited(where_, None).await?;
            let mut sql = select(r#"l."sellerId", max(l."rankScore")"#, LISTING, &where_);
            sql.push(
                r#" GROUP BY l."sellerId" ORDER BY max(l."rankScore") DESC, l."sellerId" DESC LIMIT "#,
            );
            sql.push_bind(row_count(take));
            Ok(sql.build_query_as().fetch_all(&self.db).await?)
        })
    }

    fn best_rank(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Option<f64>, FeedError>> {
        Box::pin(async move {
            let where_ = self.suited(where_, None).await?;
            // `+ 0`: of a few shops' rows, not down the order of all ranks until one of theirs comes.
            let mut sql = select(r#"max(l."rankScore" + 0)"#, LISTING, &where_);
            Ok(sql.build_query_scalar().fetch_one(&self.db).await?)
        })
    }

    fn is_fatal(&self, error: &FeedError) -> bool {
        matches!(error, FeedError::Scope(ScopeError::Db(e)) if e.kind() == DbErrorKind::PoolTimeout)
    }
}

impl Departures for ListingDb {
    type Error = FeedError;

    fn scope(
        &self,
        where_: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, FeedError>> {
        Box::pin(self.scoped(where_, teachers))
    }

    fn count(&self, where_: ListingWhere, take: i64) -> BoxFuture<'_, Result<i64, FeedError>> {
        Box::pin(async move {
            let first = usize::try_from(take).ok();
            let where_ = self.suited(where_, first).await?;
            let mut sql = QueryBuilder::new("SELECT count(*) FROM (");
            sql.push(r#"SELECT 1 FROM "Listing" l WHERE "#);
            where_.push_sql(&mut sql, "l");
            sql.push(" LIMIT ").push_bind(take).push(") counted");
            Ok(sql.build_query_scalar().fetch_one(&self.db).await?)
        })
    }
}

impl StockSource for ListingDb {
    type Error = FeedError;

    fn scope<'a>(
        &'a self,
        memo: Option<&'a RequestMemo>,
    ) -> BoxFuture<'a, Result<ListingScope, FeedError>> {
        Box::pin(async move { Ok(self.edition.scoped_listing(memo, false).await?) })
    }

    fn district<'a>(
        &'a self,
        memo: Option<&'a RequestMemo>,
        slug: &'a str,
    ) -> BoxFuture<'a, Result<Option<ListingWhere>, FeedError>> {
        Box::pin(async move { Ok(self.districts.search_scope(memo, slug).await?) })
    }

    fn count(&self, where_: ListingWhere) -> BoxFuture<'_, Result<i64, FeedError>> {
        Box::pin(async move { self.count_all(&where_).await })
    }

    fn cheapest(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Option<f64>, FeedError>> {
        Box::pin(async move {
            let where_ = self.suited(where_, None).await?;
            let mut sql = select("min(l.price)", LISTING, &where_);
            let price: Option<f64> = sql.build_query_scalar().fetch_one(&self.db).await?;
            Ok(price.map(float15))
        })
    }
}

/// The feed's filters for the counts of one request.
#[derive(Clone, Debug)]
pub struct RequestFeeds {
    pub feeds: Feeds,
    pub memo: RequestMemo,
}

/// The counts know two ways to fail. ⚠️ A failure that is not the desk's is only logged there; the feed itself meets the same one and tells.
fn for_counts(error: FeedError) -> ScopeError {
    match error {
        FeedError::Scope(error) => error,
        other => eno_db::DbError::from(eno_db::sqlx::Error::Protocol(other.to_string())).into(),
    }
}

impl FacetSource for RequestFeeds {
    fn filters(
        &self,
        params: Query,
        include_teachers: bool,
        now: DbTime,
    ) -> BoxFuture<'_, Result<Vec<ListingWhere>, ScopeError>> {
        Box::pin(async move {
            let o = FeedOptions {
                include_teachers,
                ..FeedOptions::at(now)
            };
            let found = self.feeds.build_feed_filters(Some(&self.memo), &params, &o);
            let found = found.await.map_err(for_counts)?;
            Ok(found.without(&[Tag::Text]))
        })
    }

    fn scope(&self, teachers: bool) -> BoxFuture<'_, Result<ListingScope, ScopeError>> {
        let edition = &self.feeds.listings().edition;
        Box::pin(edition.scoped_listing(Some(&self.memo), teachers))
    }

    fn groups(
        &self,
        where_: ListingWhere,
        by: &'static [&'static str],
        present: Vec<&'static str>,
    ) -> BoxFuture<'_, Result<Vec<Group>, ScopeError>> {
        Box::pin(async move {
            let listings = self.feeds.listings();
            let (db, where_) = (&listings.db, listings.suited(where_, None).await?);
            Ok(read_groups(db, by, &present, |sql| where_.push_sql(sql, "")).await?)
        })
    }

    fn count(&self, where_: ListingWhere) -> BoxFuture<'_, Result<i64, ScopeError>> {
        Box::pin(async move {
            let listings = self.feeds.listings();
            let (db, where_) = (&listings.db, listings.suited(where_, None).await?);
            Ok(read_count(db, |sql| where_.push_sql(sql, "")).await?)
        })
    }

    fn categories(&self) -> BoxFuture<'_, Result<Vec<(String, String)>, ScopeError>> {
        Box::pin(async move { Ok(read_categories(&self.feeds.listings().db).await?) })
    }
}
